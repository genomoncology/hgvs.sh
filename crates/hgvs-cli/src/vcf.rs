//! Stream and annotate a local VCF file without uploading headers, IDs or sample data.

use super::{
    Options, columns, early_structured_stderr, exit_code, filter, is_zero, needs_json,
    output::{NO_FILE, NOTHING_SORTED, OutputSink, file},
    people,
    progress::Progress,
    report, setting_exit_code, signals,
    sort::{self, Sorter},
    stderr, transcripts_parser,
};
use clap::{ArgGroup, Args, ValueEnum};
use flate2::read::MultiGzDecoder;
use hgvs_sh::{
    AnnotationResult, BatchItem, BatchRequest, Client, ClientOptions, ErrorEnvelope, Failure,
    OtherAssembly, OutputFormat, SettingOrigin, Transcripts, WrongBases, cells,
    filter::{Answer, Filter},
    shown_path,
    vcf::{
        AnnotatedVcf, Cast, ClinVarChanged, ClinVarElsewhere, Column, Header, LOOKUP_OFF,
        LineFault, Lookup, MAX_LINE_BYTES, NO_HEADER, NOTHING_MATCHED, NoteField, NotesLeftOut,
        Outcome, Overruled, Person, Question, Reads, Row, Screened, Selection, ShareDoubts,
        SortKey, SortOrder, Summary, Table, TableColumns, Unjudged, blank_line, line, on_build,
        without_mark,
    },
    wants_path,
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufRead, BufReader, Cursor, Read},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
};

/// The part of a reply that says how common a variant is.
const GNOMAD: &str = "gnomad";
const ROW_BUFFER_FLOOR: usize = 256;
/// How many rows without an answer may wait for the first one, whose release the header names.
const MOST_HELD_ROWS: usize = 1000;
const BYTE_BUFFER_CAP: usize = 4 * 1024 * 1024;
const SORTED_VCF: &str = "VCF output keeps the file's order, because the tools that index a VCF need it. Leave out --sort, or choose --tsv or --out-format ndjson.";
const COLUMNS_AND_FIELDS: &str = "--columns already decides what is looked up. Leave out --fields, or leave out --columns to get every column of those fields.";
const COLUMNS_ELSEWHERE: &str =
    "--columns is for a table. Add --tsv. JSON and VCF output choose their parts with --fields.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(super) enum OutFormat {
    Ndjson,
    Vcf,
    Tsv,
}

#[derive(Args)]
#[command(group = ArgGroup::new("reads_sample").args(["filter", "sort", "columns"]).multiple(true))]
pub(super) struct Vcf {
    /// VCF file to annotate, or '-' for standard input. Plain text, gzip and block gzip are detected by content.
    #[arg(value_name = "FILE")]
    input: PathBuf,
    /// Keep only the rows with an allele that meets this filter, such as 'pass and depth >= 20'. See hgvs filter-fields.
    #[arg(long, value_name = "FILTER")]
    filter: Option<String>,
    /// Keep instead the passed rows that --filter leaves out because the file counts no read for their share.
    #[arg(long, requires = "filter")]
    left_out_by_share: bool,
    /// Write the results in this order, such as 'gene, gq desc'. Nothing is written until the whole file is read. See hgvs filter-fields.
    #[arg(long, value_name = "FIELDS")]
    sort: Option<String>,
    /// Columns of the table, in this order, such as gene,protein,quality. They decide what is looked up. For --tsv or --out-format tsv. See hgvs filter-fields.
    #[arg(long, value_name = "COLUMNS")]
    columns: Option<String>,
    /// Sample whose depth, genotype and other values the filter, the sort and the columns read. Needed when the file has several.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    sample: Option<String>,
    #[command(flatten)]
    people: people::Options,
    /// Also return what the filter can't judge, for example because a value is missing.
    #[arg(long, requires = "filter")]
    keep_unknown: bool,
    /// Contact no service. Filter the file or change its format without annotating it.
    #[arg(long)]
    no_lookup: bool,
    /// Output format: one JSON object per row (ndjson, the default), VCF (vcf) or a table (tsv, the same as --tsv).
    #[arg(long, value_enum)]
    out_format: Option<OutFormat>,
    /// Write output atomically to FILE instead of stdout, as block gzip if the name ends in .gz or .bgz. Refuses to overwrite the input file.
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: Option<PathBuf>,
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38). Give it here when the file's header names none, or the file is refused.
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    assembly: Option<String>,
    /// Read positions as this build, whatever the header says. For a file whose header is wrong.
    #[arg(long, value_name = "ASSEMBLY", value_parser = ["GRCh37", "GRCh38"], conflicts_with = "assembly")]
    force_assembly: Option<String>,
    /// Which transcripts to return: canonical (default), all, or a comma-separated accession list.
    #[arg(long, default_value = "canonical", value_parser = transcripts_parser())]
    transcripts: Transcripts,
    /// Reply field paths, such as names,clinvar or clinvar.records.variant_id (HGVS_FIELDS).
    #[arg(long, value_delimiter = ',')]
    fields: Option<Vec<String>>,
    /// Maximum alleles in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job).
    #[arg(long)]
    batch_size: Option<NonZeroUsize>,
    /// Exit 1 after emitting every row if any allele was refused.
    #[arg(long)]
    fail_on_item_error: bool,
}

#[derive(Serialize)]
struct InterruptedVcfError<'a> {
    #[serde(flatten)]
    body: &'a ErrorEnvelope,
    first_unfinished: usize,
    failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    faults: usize,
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

#[derive(Serialize)]
struct AltEntry {
    alt: String,
    #[serde(flatten)]
    outcome: Outcome,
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

struct PreparedSelection {
    assembly: String,
    explicit_assembly: bool,
    transcripts: Transcripts,
    fields: Vec<String>,
    json_stderr: bool,
    out_format: OutFormat,
    /// None when nothing may be looked up, or nothing has to be.
    client: Option<Client>,
    /// None when the output is no table.
    table: Option<Table>,
}

/// The options that are small languages of their own.
struct Lines {
    filter: Option<Filter<Column>>,
    order: Option<SortOrder>,
    columns: Option<TableColumns>,
}

impl Lines {
    /// Whether the output, the filter or the sort needs a reply.
    fn look_up(&self) -> bool {
        self.columns
            .as_ref()
            .is_none_or(|columns| columns::needs_lookup(columns).is_some())
            || self
                .filter
                .as_ref()
                .is_some_and(|line| filter::needs_lookup(line).is_some())
            || self
                .order
                .as_ref()
                .is_some_and(|line| sort::needs_lookup(line).is_some())
    }

    /// Whether the filter or the sort names how common a variant is.
    fn name_frequencies(&self) -> bool {
        let (filter, order) = (self.filter.as_ref(), self.order.as_ref());
        filter.is_some_and(|line| line.names(&Column::is_frequency))
            || order.is_some_and(|line| line.names(&Column::is_frequency))
    }
}

impl Vcf {
    pub(super) fn run(
        self,
        cli: Options,
        flag_format: Option<OutputFormat>,
    ) -> io::Result<ExitCode> {
        let early = early_structured_stderr(flag_format);
        let lines = match self.read_lines(early) {
            Ok(lines) => lines,
            Err(code) => return Ok(code),
        };
        let mut selection = match self.prepare_selection(&cli, flag_format, &lines) {
            Ok(selection) => selection,
            Err(code) => return Ok(code),
        };
        let out_format = selection.out_format;
        let json = selection.json_stderr;
        if let Some(code) = self.check_output_conflict(&lines, out_format, json) {
            return Ok(code);
        }
        let to_file = self.output.is_some();
        let mut reader = match open_vcf_reader(&self.input, json, to_file) {
            Ok(reader) => reader,
            Err(code) => return Ok(code),
        };
        let mut line_buf = Vec::new();
        let read = read_header(&mut reader, &mut line_buf, out_format, json, to_file);
        let (mut header, header_lines) = match read {
            Ok(header) => header,
            Err(code) => return Ok(code),
        };
        if let Err(message) = self.settle_build(&mut header, &selection) {
            return Ok(report(
                json,
                2,
                &ErrorEnvelope::new("unsupported_assembly", &message),
            ));
        }
        let Lines {
            filter: line_filter,
            order,
            columns,
        } = lines;
        let reads = Reads {
            filter: line_filter.as_ref(),
            order: order.as_ref(),
            columns: columns.as_ref(),
        };
        let chosen = self.sample.as_deref();
        let assembly = selection.explicit_assembly.then_some(&*selection.assembly);
        let cast = match self.people.cast(&header, reads, chosen, assembly, json) {
            Ok(cast) => cast,
            Err(code) => return Ok(code),
        };
        let line_filter = line_filter.map(|filter| cast.filter(filter));
        let columns = columns.map(|columns| cast.columns(columns));
        let samples = cast.samples().to_vec();
        let (reads, sorts) = (line_filter.as_ref(), order.as_ref());
        if out_format == OutFormat::Tsv {
            let fields = selection.client.is_some().then_some(&*selection.fields);
            let sample = samples.first().copied();
            let mut table = Table::new(fields, columns.as_ref(), reads, sorts, sample);
            if columns.is_none() && header.notes().is_declared() {
                table.show_notes();
            }
            selection.table = Some(table);
        }
        let (rows, sorter) = self.selection(line_filter, order, samples, &header);
        let sink = match self.output.as_deref() {
            None => OutputSink::Stdout(crate::terminal::vcf(out_format)),
            Some(path) => match file(path) {
                Ok(sink) => sink,
                Err(err) => return Ok(report_output_file_error(path, &err, json)),
            },
        };
        let sink = match sorter {
            Some(sorter) => OutputSink::Sorted(Box::new(sorter), Box::new(sink)),
            None => sink,
        };
        let mut runner = VcfRunner::new(
            selection,
            rows,
            VcfFlags {
                fail_on_item_error: self.fail_on_item_error,
                json,
                quiet: cli.quiet,
            },
            sink,
            header,
            header_lines,
            !self.input.is_file(),
        );
        runner.read_from(&cast);
        match runner.process(&mut reader, &mut line_buf) {
            Ok(code) => Ok(code),
            Err(err) => {
                if let Some(out_path) = self.output.as_deref() {
                    Ok(report_output_file_error(out_path, &err, json))
                } else {
                    Err(err)
                }
            }
        }
    }

    /// Let a person overrule the header, or refuse a file that isn't on the build asked for.
    fn settle_build(
        &self,
        header: &mut Header,
        selection: &PreparedSelection,
    ) -> Result<(), String> {
        if let Some(build) = &self.force_assembly {
            header.read_as(build);
        }
        if selection.client.is_none() {
            return Ok(());
        }
        let (build, explicit) = (&selection.assembly, selection.explicit_assembly);
        header.check_assembly(build, explicit).map_err(|message| {
            match header.way_out(build, explicit) {
                Some(advice) => format!("{message} {advice}"),
                None => message,
            }
        })
    }

    /// Which rows of this file to write, and in which order.
    fn selection(
        &self,
        filter: Option<Filter<Column>>,
        order: Option<SortOrder>,
        samples: Vec<usize>,
        header: &Header,
    ) -> (Option<Selection>, Option<Sorter>) {
        let sorter = order.map(|order| Sorter::new(order, samples.first().copied()));
        let rows = filter.map(|filter| {
            let mut rows = Selection::new(filter, samples, self.keep_unknown);
            if self.left_out_by_share {
                rows = rows.left_out_by_share();
            }
            if rows.filter.sample().is_none() {
                rows.note_samples(header);
            }
            rows
        });
        (rows, sorter)
    }

    /// The filter, the sort and the columns, before anything else happens.
    fn read_lines(&self, json: bool) -> Result<Lines, ExitCode> {
        let usage = |message: &str| report(json, 2, &ErrorEnvelope::new("usage", message));
        let refuse = |message: Option<String>| match message.filter(|_| self.no_lookup) {
            Some(message) => Err(usage(&message)),
            None => Ok(()),
        };
        let line = self.filter.as_ref();
        let filter = line.map(|line| filter::read(line, json)).transpose()?;
        refuse(filter.as_ref().and_then(filter::needs_lookup))?;
        let line = self.sort.as_ref();
        let order = line.map(|line| sort::read(line, json)).transpose()?;
        refuse(order.as_ref().and_then(sort::needs_lookup))?;
        let line = self.columns.as_ref();
        let columns = line.map(|line| columns::read(line, json)).transpose()?;
        refuse(columns.as_ref().and_then(columns::needs_lookup))?;
        if columns.is_some() && self.fields.is_some() {
            return Err(usage(COLUMNS_AND_FIELDS));
        }
        if filter.is_none() && columns.as_ref().is_some_and(TableColumns::needs_filter) {
            return Err(usage(NOTHING_MATCHED));
        }
        Ok(Lines {
            filter,
            order,
            columns,
        })
    }

    fn prepare_selection(
        &self,
        cli: &Options,
        flag_format: Option<OutputFormat>,
        lines: &Lines,
    ) -> Result<PreparedSelection, ExitCode> {
        let early = early_structured_stderr(flag_format);
        let conflict = match (self.out_format, flag_format) {
            (Some(OutFormat::Ndjson), Some(OutputFormat::Tsv)) => Some(("--tsv", "ndjson")),
            (Some(OutFormat::Vcf), Some(OutputFormat::Tsv)) => Some(("--tsv", "vcf")),
            (Some(OutFormat::Vcf), Some(OutputFormat::Json)) => Some(("--json", "vcf")),
            (Some(OutFormat::Tsv), Some(OutputFormat::Json)) => Some(("--json", "tsv")),
            _ => None,
        };
        if let Some((flag, other)) = conflict {
            let message = format!(
                "Two different output formats were given on one line. Choose {flag} or --out-format {other}."
            );
            return Err(report(early, 2, &ErrorEnvelope::new("usage", &message)));
        }
        let options = ClientOptions {
            url: cli.url.clone(),
            allow_insecure_http: cli.allows_insecure_http(),
            config: cli.config.clone(),
            profile: cli.profile.clone(),
            assembly: self.force_assembly.clone().or(self.assembly.clone()),
            // The columns win over a saved default.
            fields: match &lines.columns {
                Some(_) => Some(vec!["names".to_owned()]),
                None => self.fields.clone(),
            },
            batch_size: self.batch_size,
            parallel: cli.parallel,
            max_retries: cli.max_retries,
            timeout_ms: cli.timeout,
            api_key: None,
        };
        let resolved = super::resolve_settings(
            &[(&options, SettingOrigin::Flag)],
            &[(flag_format, SettingOrigin::Flag)],
        )
        .map_err(|err| report(early, setting_exit_code(&err), &err.failure.body))?;
        let out_format = self.out_format.unwrap_or(match resolved.format {
            OutputFormat::Tsv => OutFormat::Tsv,
            OutputFormat::Json | OutputFormat::Text => OutFormat::Ndjson,
        });
        let json_stderr = matches!(resolved.format, OutputFormat::Json | OutputFormat::Tsv);
        if out_format != OutFormat::Ndjson
            && let Some(refusal) = needs_json(&resolved.fields, "--out-format ndjson")
        {
            return Err(report(json_stderr, 2, &refusal));
        }
        let mut fields: Vec<String> = match &lines.columns {
            Some(columns) => {
                let fields = columns.reply_fields().into_iter();
                fields.map(str::to_owned).collect()
            }
            None => resolved.fields.clone(),
        };
        // Nobody chose the parts, so a row shows the counts that decided about it.
        if out_format == OutFormat::Ndjson
            && self.fields.is_none()
            && lines.name_frequencies()
            && !wants_path(&fields, GNOMAD)
        {
            fields.push(GNOMAD.to_owned());
        }
        let client = if self.no_lookup || !lines.look_up() {
            None
        } else {
            let client = super::connect(&resolved);
            Some(client.map_err(|error| report(json_stderr, exit_code(&error), &error.body))?)
        };
        Ok(PreparedSelection {
            assembly: resolved.assembly,
            // A saved default says nothing about this file. Only a flag on the
            // command vouches for a file that does not name its own build.
            explicit_assembly: resolved.assembly_origin == SettingOrigin::Flag,
            transcripts: self.transcripts.clone(),
            fields,
            json_stderr,
            out_format,
            client,
            table: None,
        })
    }

    fn check_output_conflict(
        &self,
        lines: &Lines,
        out_format: OutFormat,
        json: bool,
    ) -> Option<ExitCode> {
        let wrong = if lines.order.is_some() && out_format == OutFormat::Vcf {
            Some(SORTED_VCF)
        } else {
            let is_table = out_format == OutFormat::Tsv;
            (lines.columns.is_some() && !is_table).then_some(COLUMNS_ELSEWHERE)
        };
        if let Some(message) = wrong {
            return Some(report(json, 2, &ErrorEnvelope::new("usage", message)));
        }
        let out_path = self.output.as_deref()?;
        if out_path.is_dir() {
            return Some(report(
                json,
                2,
                &ErrorEnvelope::new(
                    "usage",
                    &format!(
                        "Cannot write output to '{}': path is a directory.",
                        shown_path(out_path)
                    ),
                ),
            ));
        }
        if self.input != Path::new("-")
            && (self.input == out_path
                || same_file::is_same_file(&self.input, out_path).unwrap_or(false))
        {
            return Some(report(
                json,
                2,
                &ErrorEnvelope::new(
                    "usage",
                    &format!(
                        "Output path '{}' (-o) must not overwrite the input file. Choose a different path.",
                        shown_path(out_path)
                    ),
                ),
            ));
        }
        None
    }
}

pub(super) fn report_output_file_error(path: &Path, err: &io::Error, json: bool) -> ExitCode {
    let detail = err.to_string().replace(['\r', '\n'], " ");
    report(
        json,
        5,
        &ErrorEnvelope::new(
            "io_error",
            &format!(
                "Cannot write output to '{}': {detail}. Check the path and permissions.",
                shown_path(path)
            ),
        ),
    )
}

fn open_vcf_reader(
    path: &Path,
    json: bool,
    to_file: bool,
) -> Result<BufReader<Box<dyn Read>>, ExitCode> {
    let mut raw: Box<dyn Read> = if path == Path::new("-") {
        Box::new(signals::interruptible_stdin())
    } else {
        let file = File::open(path).map_err(|err| {
            report(
                json,
                2,
                &ErrorEnvelope::new(
                    "usage",
                    &format!(
                        "Cannot read VCF '{}': {err}. Check the path and permissions.",
                        shown_path(path)
                    ),
                ),
            )
        })?;
        if file.metadata().is_ok_and(|meta| meta.is_dir()) {
            return Err(report(
                json,
                2,
                &ErrorEnvelope::new(
                    "usage",
                    &format!(
                        "Cannot read VCF '{}': path is a directory. Pass a VCF file or '-'.",
                        shown_path(path)
                    ),
                ),
            ));
        }
        Box::new(file)
    };
    let mut magic = [0u8; 2];
    let mut read_so_far = 0;
    while read_so_far < magic.len() {
        if signals::is_interrupted() {
            return Err(report_vcf_sigint(json, 1, 0, 0, to_file));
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
            Err(_) if signals::is_interrupted() => {
                return Err(report_vcf_sigint(json, 1, 0, 0, to_file));
            }
            Err(err) => {
                return Err(report(
                    json,
                    5,
                    &ErrorEnvelope::new("io_error", &format!("Failed to read input: {err}")),
                ));
            }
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
    line_buf: &mut Vec<u8>,
    out_format: OutFormat,
    json: bool,
    to_file: bool,
) -> Result<(Header, Vec<String>), ExitCode> {
    let mut header = Header::default();
    let mut lines = Vec::new();
    let mut line_no = 0usize;
    loop {
        if signals::is_interrupted() {
            return Err(report_vcf_sigint(json, 1, 0, 0, to_file));
        }
        line_buf.clear();
        line_no += 1;
        let line = loop {
            match read_bounded_line(reader, line_buf) {
                Err(LineError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Ok(Some(line)) => break line,
                Ok(None) => {
                    return Err(report(
                        json,
                        2,
                        &ErrorEnvelope::new("invalid_vcf", NO_HEADER),
                    ));
                }
                Err(err) => return Err(report_header_line_error(err, line_no, json, to_file)),
            }
        };
        let line = without_mark(line, line_no);
        let done = header
            .read(line, line_no)
            .map_err(|message| report(json, 2, &ErrorEnvelope::new("invalid_vcf", &message)))?;
        if out_format == OutFormat::Vcf {
            lines.push(line.to_owned());
        }
        if done {
            return Ok((header, lines));
        }
    }
}

fn report_header_line_error(err: LineError, line_no: usize, json: bool, to_file: bool) -> ExitCode {
    match err {
        LineError::Io(_) if signals::is_interrupted() => report_vcf_sigint(json, 1, 0, 0, to_file),
        LineError::Io(io_err) => report(
            json,
            5,
            &ErrorEnvelope::new("io_error", &format!("Failed to read VCF header: {io_err}")),
        ),
        LineError::Text(fault) => report(
            json,
            2,
            &ErrorEnvelope::new("invalid_vcf", &fault.in_header(line_no)),
        ),
    }
}

struct VcfFlags {
    fail_on_item_error: bool,
    json: bool,
    quiet: bool,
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
) -> Option<String> {
    if failure.body.error.code != "source_unavailable" || !wants_path(asked, GNOMAD) {
        return None;
    }
    let info = client.info().ok()?;
    let has_it = |sources: &[String]| sources.iter().any(|source| source == GNOMAD);
    let holding = info
        .assemblies
        .iter()
        .filter(|build| has_it(&build.sources));
    let holding: Vec<_> = holding.map(|build| build.name.as_str()).collect();
    if holding.contains(&assembly) {
        return None;
    }
    Some(if holding.is_empty() {
        "The service has no gnomAD frequencies.".to_owned()
    } else {
        format!(
            "The service has gnomAD's frequencies for {} only, and this is {assembly}.",
            holding.join(" and ")
        )
    })
}

struct Service {
    client: Client,
    queue: hgvs_sh::BatchQueue<Reply>,
}

struct VcfRunner<'a> {
    assembly: String,
    question: Question,
    selection: Option<Selection>,
    /// The sample whose values a field without a name in front has.
    sample: Option<usize>,
    /// None when nothing may be looked up.
    service: Option<Service>,
    out_format: OutFormat,
    /// None when the output is no table.
    table: Option<Table>,
    annotated: AnnotatedVcf,
    flags: VcfFlags,
    sink: OutputSink<'a>,
    header: Header,
    header_lines: Vec<String>,
    header_written: bool,
    /// Rows of a VCF that are done, and wait for the header.
    held: Vec<u8>,
    progress: Progress,
    summary: Summary,
    rows_queued: usize,
    rows_emitted: usize,
    pending_rows: VecDeque<PendingRow>,
    pending_bytes: usize,
    batch_targets: VecDeque<(usize, usize)>,
    /// The input is a pipe, which may make a row wait for the next.
    may_wait: bool,
    scratch: String,
}

impl<'a> VcfRunner<'a> {
    fn new(
        prepared: PreparedSelection,
        selection: Option<Selection>,
        flags: VcfFlags,
        sink: OutputSink<'a>,
        header: Header,
        header_lines: Vec<String>,
        may_wait: bool,
    ) -> Self {
        let filter = selection.as_ref().map(|rows| &rows.filter);
        let order = match &sink {
            OutputSink::Sorted(sorter, _) => Some(sorter.order()),
            _ => None,
        };
        let PreparedSelection {
            assembly,
            transcripts,
            fields,
            out_format,
            client,
            table,
            ..
        } = prepared;
        let question = Question::new(
            fields,
            transcripts,
            filter,
            order,
            out_format == OutFormat::Tsv,
        );
        let service = client.map(|client| {
            let (question, assembly) = (question.clone(), assembly.clone());
            let queue = client
                .batch_queue(move |worker, variants| ask(&question, &assembly, worker, variants));
            Service { client, queue }
        });
        let looked_up = service.is_some().then_some(&*question.fields);
        let annotated = AnnotatedVcf::new(selection.is_some(), looked_up);
        let progress = Progress::for_vcf(flags.quiet, None);
        let mut summary = Summary::new(selection.as_ref(), question.is_only_listed());
        if table.as_ref().is_some_and(Table::hides_answers) {
            summary.count_lines();
        }
        Self {
            assembly,
            question,
            table,
            annotated,
            selection,
            sample: None,
            service,
            out_format,
            flags,
            sink,
            header,
            header_lines,
            header_written: false,
            held: Vec::new(),
            progress,
            summary,
            rows_queued: 0,
            rows_emitted: 0,
            pending_rows: VecDeque::new(),
            pending_bytes: 0,
            may_wait,
            batch_targets: VecDeque::new(),
            scratch: String::new(),
        }
    }

    /// Say whose values the question reads.
    fn read_from(&mut self, cast: &Cast) {
        self.sample = cast.samples().first().copied();
        self.summary.read_from(cast);
        self.summary
            .count_people(cast.family().cloned(), cast.shares().to_vec());
        self.summary.read_as(&self.header);
    }

    /// The rows of the file that are done: written, or left out by the filter.
    fn finished_rows(&self) -> usize {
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
            && self.out_format == OutFormat::Vcf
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
            OutFormat::Ndjson => Ok(()),
            OutFormat::Vcf => self.write_vcf_header(),
            OutFormat::Tsv => self.write_tsv_header(),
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

    fn write_tsv_header(&mut self) -> io::Result<()> {
        match &self.table {
            Some(table) => self.sink.write_cells(table.header()),
            None => Ok(()),
        }
    }

    fn process(
        mut self,
        reader: &mut BufReader<Box<dyn Read>>,
        line_buf: &mut Vec<u8>,
    ) -> io::Result<ExitCode> {
        let _active = self
            .service
            .as_ref()
            .map(|service| signals::watch(&service.client));
        let mut next_row = 0usize;
        let mut pending_blank: Option<usize> = None;
        'rows: loop {
            if signals::is_interrupted() {
                return Ok(self.report_sigint());
            }
            line_buf.clear();
            let line = loop {
                match read_bounded_line(reader, line_buf) {
                    Ok(Some(line)) => break line,
                    Ok(None) => break 'rows,
                    Err(LineError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                        if let Some(code) = self.hand_over(hgvs_sh::BatchQueue::pause)? {
                            return Ok(code);
                        }
                        // Nothing is on its way. Show what is ready while the input pauses.
                        if self.service.is_none() && self.sink.is_stdout() {
                            self.sink.flush()?;
                        }
                    }
                    Err(_) if signals::is_interrupted() => return Ok(self.report_sigint()),
                    Err(err) => {
                        return Ok(self
                            .abandon_input()?
                            .unwrap_or_else(|| self.report_read_error(err, next_row + 1)));
                    }
                }
            };
            if signals::is_interrupted() {
                return Ok(self.report_sigint());
            }
            if line.trim().is_empty() {
                pending_blank.get_or_insert(next_row + 1);
                continue;
            }
            if let Some(blank_row) = pending_blank.take() {
                if let Some(code) = self.abandon_input()? {
                    return Ok(code);
                }
                return Ok(self.report_interruption(
                    2,
                    &ErrorEnvelope::new("invalid_vcf", &blank_line(blank_row)),
                ));
            }
            next_row += 1;
            if let Some(code) = self.ingest_row(line, next_row)? {
                return Ok(code);
            }
            if let Some(code) = self.drain_batches(false)? {
                return Ok(code);
            }
            if self.may_wait
                && !reader.buffer().contains(&b'\n')
                && let Some(code) = self.hand_over_waiting()?
            {
                return Ok(code);
            }
        }
        if let Some(code) = self.drain_batches(true)? {
            return Ok(code);
        }
        self.drain_ready_rows()?;
        self.finish()
    }

    fn classify_alleles(
        &mut self,
        row: &Row<'_>,
        screened: Option<&[Screened]>,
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
                    AltSlot::Ready(Box::new(AltEntry {
                        alt,
                        outcome: Outcome::NotLookedUp { reason },
                        shown: None,
                        lines: Vec::new(),
                    }))
                }
            });
        }
        (slots, lookups)
    }

    fn ingest_row(&mut self, line: &str, row_number: usize) -> io::Result<Option<ExitCode>> {
        let row = match Row::parse(line, row_number) {
            Ok(row) => row,
            Err(message) => {
                if let Some(code) = self.abandon_input()? {
                    return Ok(Some(code));
                }
                return Ok(Some(self.report_interruption(
                    2,
                    &ErrorEnvelope::new("invalid_vcf", &message),
                )));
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
                .any(|allele| selection.lets_through(allele.outlook))
        {
            // Nothing a lookup could say would keep the row.
            self.summary.leave_out(selection, screened);
            self.progress
                .tick(self.finished_rows(), self.summary.refused());
            return self.hand_over_waiting();
        }
        let (slots, lookups) = self.classify_alleles(&row, screened.as_deref());
        if lookups.is_empty() && self.pending_rows.is_empty() {
            let entries = collect_ready_entries(slots);
            self.finish_row(&row, screened, entries)?;
            let flush_every = self
                .service
                .as_ref()
                .map_or(ROW_BUFFER_FLOOR, |service| service.client.batch_size());
            if self.sink.is_stdout()
                && (self.rows_emitted == 1 || self.rows_emitted.is_multiple_of(flush_every))
            {
                self.sink.flush()?;
            }
            self.progress
                .tick(self.finished_rows(), self.summary.refused());
            return Ok(None);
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
            if let Some(code) = self.drain_batches(false)? {
                return Ok(Some(code));
            }
        }
        Ok(None)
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
    fn drain_batches(&mut self, all: bool) -> io::Result<Option<ExitCode>> {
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
            if let Some(code) = self.take_answer()? {
                return Ok(Some(code));
            }
        }
        Ok(None)
    }

    /// Rows that wait for a fuller request may have waited long enough, and answers may have come.
    /// A pipe can be slow, and so can a long run of rows that need no lookup.
    fn hand_over_waiting(&mut self) -> io::Result<Option<ExitCode>> {
        self.hand_over(hgvs_sh::BatchQueue::check_time)
    }

    fn hand_over(
        &mut self,
        is_ready: fn(&mut hgvs_sh::BatchQueue<Reply>) -> bool,
    ) -> io::Result<Option<ExitCode>> {
        while self
            .service
            .as_mut()
            .is_some_and(|service| is_ready(&mut service.queue))
        {
            if let Some(code) = self.take_answer()? {
                return Ok(Some(code));
            }
        }
        Ok(None)
    }

    /// The input went wrong. Its last rows, not sent yet, get no answer, and the message says why.
    fn abandon_input(&mut self) -> io::Result<Option<ExitCode>> {
        if let Some(service) = &mut self.service {
            let answered = self.batch_targets.len() - service.queue.abandon();
            self.batch_targets.truncate(answered);
        }
        self.drain_batches(true)
    }

    fn take_answer(&mut self) -> io::Result<Option<ExitCode>> {
        let (done, refused) = (self.finished_rows(), self.summary.refused());
        let Some(service) = &mut self.service else {
            return Ok(None);
        };
        let reply = service.queue.pop(|| self.progress.tick(done, refused));
        if signals::is_interrupted() {
            return Ok(Some(self.report_sigint()));
        }
        let outcomes = match reply {
            Some(Ok(items)) => items,
            Some(Err(mut failure)) => {
                if let Some(reason) = no_frequencies(
                    &failure,
                    &service.client,
                    &self.question.asked,
                    &self.assembly,
                ) {
                    failure.body.error.message = reason;
                }
                return Ok(Some(self.report_failure(&failure)));
            }
            None => return Err(io::Error::other("a row has no answer")),
        };
        for item in outcomes {
            if let Some((place, alt_idx)) = self.batch_targets.pop_front() {
                self.apply_outcome(place, alt_idx, item);
            }
            // Write each row at once, so its answer needn't wait for the rest of the reply.
            self.drain_ready_rows()?;
        }
        if self.sink.is_stdout() {
            self.sink.flush()?;
        }
        self.progress
            .update(self.finished_rows(), self.summary.refused());
        Ok(None)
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
        if self.out_format == OutFormat::Vcf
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
                shown,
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
            self.finish_row(&columns, row.screened, entries)?;
        }
        Ok(())
    }

    /// Every lookup for the row is done. Write it, unless the filter leaves it out.
    fn finish_row(
        &mut self,
        row: &Row<'_>,
        screened: Option<Vec<Screened>>,
        mut entries: Vec<AltEntry>,
    ) -> io::Result<()> {
        self.summary
            .compare_row(entries.iter().map(|entry| &entry.outcome));
        let mut answers = None;
        if let (Some(selection), Some(mut screened)) = (&mut self.selection, screened) {
            for reply in entries.iter().filter_map(|entry| entry.outcome.reply()) {
                selection.sought.see(reply);
            }
            let replies: Vec<_> = entries.iter().map(|entry| entry.outcome.reply()).collect();
            let found = selection.answers(row, &mut screened, &replies);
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
            }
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
        if self.out_format == OutFormat::Ndjson {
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
        if self.sink.is_stdout() {
            self.progress.clear_before_stdout();
        }
        self.ensure_header_written()?;
        match self.out_format {
            OutFormat::Ndjson => {
                let matched = answers.map(|answers| {
                    let met = entries.iter().zip(answers);
                    met.filter(|(_, answer)| **answer == Answer::Yes)
                        .map(|(entry, _)| entry.alt.as_str())
                        .collect()
                });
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
            OutFormat::Vcf => {
                let outcomes: Vec<_> = entries.iter().map(|entry| &entry.outcome).collect();
                self.scratch.clear();
                let line = &mut self.scratch;
                self.annotated.line(row, answers, &outcomes, line);
                if self.header_written || matches!(self.sink, OutputSink::Sorted(..)) {
                    self.sink.write_all(line.as_bytes())?;
                } else {
                    self.held.extend_from_slice(line.as_bytes());
                }
            }
            OutFormat::Tsv => self.write_table_lines(row, answers, entries)?,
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
            for cells in table.to_save(lines, outcome) {
                self.sink.write_cells(&cells)?;
            }
            self.summary.lines_written(&entry.lines);
            left_out += usize::from(!table.has_notes() && !note.is_empty());
        }
        if is_new || left_out > 0 {
            self.summary.leave_out_notes(left_out, is_new);
        }
        Ok(())
    }

    fn finish(mut self) -> io::Result<ExitCode> {
        if matches!(self.sink, OutputSink::Sorted(..)) {
            self.write_header()?;
            self.header_written = true;
        }
        if let OutputSink::Sorted(sorter, out) = self.sink {
            self.sink = *out;
            self.progress.clear();
            let sink = &mut self.sink;
            let (done, total) =
                sorter.finish(signals::is_interrupted, |line| sink.write_all(line))?;
            if done < total {
                sink.flush()?;
                let written = if sink.is_stdout() { done } else { 0 };
                return Ok(report_stopped_sort(self.flags.json, written, total));
            }
        }
        self.progress.clear();
        self.let_go()?;
        self.summary.compare_builds(&self.header);
        let code = if self.summary.faults() > 0 {
            4
        } else if self.summary.has_too_many_misfits()
            || (self.flags.fail_on_item_error && self.summary.refused() > 0)
        {
            1
        } else {
            0
        };
        self.sink.commit()?;
        if let Some(rows) = &self.selection {
            self.summary.not_found(&rows.sought);
        }
        if self.flags.quiet {
            let hides_unknown = (self.selection.as_ref()).is_some_and(|rows| !rows.keep_unknown);
            say_even_when_quiet(&self.summary, hides_unknown, self.flags.json);
        } else {
            let keeps_unknown = self.selection.is_none_or(|rows| rows.keep_unknown);
            let looks_up = self.service.is_some();
            if self.flags.json {
                stderr::write_json(&self.summary);
            } else {
                for line in self.summary.lines(looks_up, !keeps_unknown) {
                    stderr::write_line(&line);
                }
            }
        }
        Ok(ExitCode::from(code))
    }

    fn report_failure(&mut self, failure: &Failure) -> ExitCode {
        self.report_interruption(exit_code(failure), &failure.body)
    }

    fn report_read_error(&mut self, err: LineError, row_number: usize) -> ExitCode {
        match err {
            LineError::Io(io_err) => self.report_interruption(
                5,
                &ErrorEnvelope::new("io_error", &format!("Failed to read input: {io_err}")),
            ),
            LineError::Text(fault) => self.report_interruption(
                2,
                &ErrorEnvelope::new("invalid_vcf", &fault.in_row(row_number)),
            ),
        }
    }

    fn report_sigint(&mut self) -> ExitCode {
        self.progress.clear();
        if matches!(self.sink, OutputSink::Sorted(..)) {
            return report_stopped_sort(self.flags.json, 0, 0);
        }
        self.leave_what_is_done();
        report_vcf_sigint(
            self.flags.json,
            self.finished_rows() + 1,
            self.summary.refused(),
            self.summary.faults(),
            !self.sink.is_stdout(),
        )
    }

    /// A run that stops leaves its rows on stdout.
    fn leave_what_is_done(&mut self) {
        if self.sink.is_stdout() {
            let written = if self.held.is_empty() {
                Ok(())
            } else {
                self.let_go()
            };
            let _ = written.and_then(|()| self.sink.flush());
        }
    }

    fn report_interruption(&mut self, code: u8, body: &ErrorEnvelope) -> ExitCode {
        self.progress.clear();
        let mut body = body.clone();
        if let Some(note) = self.sink.left_behind() {
            let said = &mut body.error.message;
            if !said.ends_with(['.', '?', '!']) {
                said.push('.');
            }
            said.push(' ');
            said.push_str(note);
        }
        let body = &body;
        if matches!(self.sink, OutputSink::Sorted(..)) {
            return report(self.flags.json, code, body);
        }
        self.leave_what_is_done();
        if self.finished_rows() == 0 {
            return report(self.flags.json, code, body);
        }
        let first_unfinished = self.finished_rows() + 1;
        if self.flags.json {
            let payload = InterruptedVcfError {
                body,
                first_unfinished,
                failed: self.summary.refused(),
                faults: self.summary.faults(),
            };
            stderr::write_json(&payload);
        } else {
            stderr::write_line(&format!(
                "{}: {}",
                body.error.code,
                cells::problem(&body.error)
            ));
            stderr::write_line(&format!(
                "stopped before row {first_unfinished}: {} refused earlier",
                self.summary.refused()
            ));
        }
        ExitCode::from(code)
    }
}

/// Ctrl-C came while a sorted list was read, or after some of its lines were written.
fn report_stopped_sort(json: bool, written: usize, total: usize) -> ExitCode {
    let message = match (written, json) {
        (0, true) => {
            format!("Interrupted by Ctrl-C. {NOTHING_SORTED}")
        }
        (0, false) => "nothing was written, because --sort writes at the end".to_owned(),
        (_, true) => {
            format!("Interrupted by Ctrl-C after {written} of {total} lines were written.")
        }
        (_, false) => format!("stopped after {written} of {total} lines were written"),
    };
    report(json, 130, &ErrorEnvelope::new("interrupted", &message))
}

fn report_vcf_sigint(
    json: bool,
    first_unfinished: usize,
    alleles_refused: usize,
    faults: usize,
    to_file: bool,
) -> ExitCode {
    let no_file = if to_file {
        format!(". {NO_FILE}")
    } else {
        String::new()
    };
    let body = ErrorEnvelope::new(
        "interrupted",
        &format!("Interrupted by Ctrl-C; stopped before row {first_unfinished}{no_file}"),
    );
    if json {
        let payload = InterruptedVcfError {
            body: &body,
            first_unfinished,
            failed: alleles_refused,
            faults,
        };
        stderr::write_json(&payload);
    } else if alleles_refused > 0 {
        stderr::write_line(&format!(
            "interrupted: stopped before row {first_unfinished} ({alleles_refused} refused earlier){no_file}"
        ));
    } else {
        stderr::write_line(&format!(
            "interrupted: stopped before row {first_unfinished}{no_file}"
        ));
    }
    ExitCode::from(130)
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

/// Annotate rows that a test writes, after the header.
#[cfg(test)]
pub(super) fn run_from_pipe(
    client: Client,
    filter: Option<&str>,
    may_wait: bool,
    rows: Box<dyn Read>,
    out: Box<dyn io::Write>,
) -> io::Result<ExitCode> {
    let selection = PreparedSelection {
        assembly: "GRCh38".to_owned(),
        explicit_assembly: true,
        transcripts: Transcripts::default(),
        fields: vec!["clinvar".to_owned()],
        json_stderr: true,
        out_format: OutFormat::Ndjson,
        client: Some(client),
        table: None,
    };
    let filter = filter.map(|line| {
        let filter = filter::read(line, true).expect("a filter that can be read");
        Selection::new(filter, Vec::new(), false)
    });
    let flags = VcfFlags {
        fail_on_item_error: false,
        json: true,
        quiet: true,
    };
    let sink = OutputSink::Stdout(io::BufWriter::new(out));
    let header = Header::default();
    VcfRunner::new(selection, filter, flags, sink, header, Vec::new(), may_wait)
        .process(&mut BufReader::new(rows), &mut Vec::new())
}

/// A script that asks for quiet still hears whether the bases or the header fit the genome build,
/// of a person whom nobody typed, of a header that names another release than
/// later answers, of rows left out that ClinVar has only in another record or because nobody counted
/// their share, and of what the filter couldn't judge.
fn say_even_when_quiet(summary: &Summary, hides_unknown: bool, json: bool) {
    #[derive(Serialize)]
    struct Said<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        read_as: Option<&'a Overruled>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        people: Vec<&'a Person>,
        #[serde(skip_serializing_if = "Option::is_none")]
        other_assembly: Option<&'a OtherAssembly>,
        #[serde(skip_serializing_if = "Option::is_none")]
        wrong_bases: Option<&'a WrongBases>,
        #[serde(skip_serializing_if = "Option::is_none")]
        my_notes_left_out: Option<&'a NotesLeftOut>,
        #[serde(skip_serializing_if = "Option::is_none")]
        clinvar_changed: Option<&'a ClinVarChanged>,
        #[serde(skip_serializing_if = "Option::is_none")]
        clinvar_elsewhere: Option<&'a ClinVarElsewhere>,
        #[serde(skip_serializing_if = "Option::is_none")]
        share_not_counted: Option<&'a ShareDoubts>,
        #[serde(flatten)]
        unjudged: Option<Unjudged<'a>>,
    }

    let (people, notes): (Vec<_>, Vec<_>) = summary.chosen_by_header().unzip();
    let said = Said {
        read_as: summary.overruled(),
        people,
        other_assembly: summary.other_assembly(),
        wrong_bases: summary.wrong_bases(),
        my_notes_left_out: summary.notes_left_out(),
        clinvar_changed: summary.clinvar_changed(),
        clinvar_elsewhere: summary.clinvar_elsewhere(),
        share_not_counted: summary.share_not_counted(),
        unjudged: summary.unjudged(hides_unknown),
    };
    let mut lines = Vec::new();
    lines.extend(said.read_as.map(Overruled::note));
    lines.extend((!notes.is_empty()).then(|| notes.join(" ")));
    lines.extend(said.other_assembly.map(OtherAssembly::line));
    lines.extend(said.wrong_bases.map(|wrong| wrong.note.clone()));
    lines.extend(said.my_notes_left_out.map(|left| left.note.clone()));
    lines.extend(said.clinvar_changed.map(|changed| changed.note.clone()));
    lines.extend(said.clinvar_elsewhere.map(ClinVarElsewhere::line));
    lines.extend(said.share_not_counted.map(ShareDoubts::line));
    lines.extend(said.unjudged.iter().flat_map(|open| open.lines.clone()));
    if lines.is_empty() {
        return;
    }
    if json {
        stderr::write_json(&said);
    } else {
        for line in lines {
            stderr::write_line(&line);
        }
    }
}
