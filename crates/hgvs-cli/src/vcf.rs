//! Stream and annotate a local VCF file without uploading headers, IDs or sample data.

mod counts;
pub(crate) mod why;

use super::{
    Options, columns, early_structured_stderr, exit_code, filter, is_zero, needs_json, people,
    progress::Progress, report, setting_exit_code, signals, sort, stderr, transcripts_parser,
};
use clap::{ArgGroup, Args, ValueEnum};
use hgvs_sh::{
    Client, ClientOptions, ErrorEnvelope, OtherAssembly, OutputFormat, SettingOrigin, Transcripts,
    VcfStream, WrongBases, cells,
    filter::Filter,
    shown_path,
    vcf::{
        Cast, ClinVarChanged, ClinVarElsewhere, Column, Header, NOTHING_MATCHED, NotesLeftOut,
        Overruled, Person, Reads, ShareDoubts, SortOrder, Summary, TableColumns, Unjudged,
    },
    vcf_stream::{
        Cause, Destination, Event, Format, InputError, Options as Run, OutputSink, Stop, file,
    },
    wants_path,
};
use serde::Serialize;
use std::{
    io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
};

const NOTHING_SORTED: &str = "Nothing was written, because --sort writes at the end.";
const NO_FILE: &str = "No file was written.";
/// The part of a reply that says how common a variant is.
const GNOMAD: &str = "gnomad";
const SORTED_VCF: &str = "VCF output keeps the file's order, because the tools that index a VCF need it. Leave out --sort, or choose --tsv or --out-format ndjson.";
const COLUMNS_AND_FIELDS: &str = "--columns already decides what is looked up. Leave out --fields, or leave out --columns to get every column of those fields.";
const COLUMNS_ELSEWHERE: &str =
    "--columns is for a table. Add --tsv. JSON and VCF output choose their parts with --fields.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(super) enum OutFormat {
    Ndjson,
    Vcf,
    Tsv,
    Xlsx,
}

#[derive(Args)]
#[command(group = ArgGroup::new("reads_sample").args(["filter", "sort", "columns","counts"]).multiple(true))]
pub(super) struct Vcf {
    /// VCF file to annotate, or '-' for standard input. Plain text, gzip and block gzip are detected by content.
    #[arg(value_name = "FILE")]
    input: PathBuf,
    /// Show circles, family questions and chart bars. Add --filter two_hits to count pairs by allele. Add --json for JSON.
    #[arg(long, conflicts_with_all=["sort","columns","keep_unknown","left_out_by_share","fields","out_format","fail_on_item_error"])]
    counts: bool,
    /// Explain why a row, a place (7:140753336 or '7:140753336 A>T') or a gene is listed or hidden. Add --json for JSON.
    #[arg(long,value_name="ROW_OR_PLACE_OR_GENE",conflicts_with_all=["counts","sort","columns","left_out_by_share","fields","out_format","fail_on_item_error"])]
    why: Option<String>,
    /// Keep only the rows with an allele that meets this filter, such as 'pass and depth >= 20'. See hgvs filter-fields.
    #[arg(long, value_name = "FILTER")]
    filter: Option<String>,
    /// Keep instead the passed rows that --filter leaves out because the file counts no read for their share.
    #[arg(long, requires = "filter")]
    left_out_by_share: bool,
    /// Write the results in this order, such as 'gene, gq desc'. Nothing is written until the whole file is read. See hgvs filter-fields.
    #[arg(long, value_name = "FIELDS")]
    sort: Option<String>,
    /// Columns of the table, in this order, such as gene,protein,quality. They decide what is looked up. For TSV or Excel output. See hgvs filter-fields.
    #[arg(long, value_name = "COLUMNS")]
    columns: Option<String>,
    /// Choose whose depth, genotype or other sample values to read when several samples are possible. Skip this for columns such as position.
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
    /// Output format: one JSON object per row (ndjson, the default), VCF (vcf), tab-separated text (tsv) or Excel (xlsx). An .xlsx output name selects Excel.
    #[arg(long, value_enum)]
    out_format: Option<OutFormat>,
    /// Write output atomically to FILE instead of stdout, as block gzip if the name ends in .gz or .bgz. Refuses to overwrite the input file.
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: Option<PathBuf>,
    /// If the header names no build, give it here or lookups are refused. Without lookups you can leave it out.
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

struct PreparedSelection {
    assembly: String,
    explicit_assembly: bool,
    transcripts: Transcripts,
    fields: Vec<String>,
    json_stderr: bool,
    json_report: bool,
    out_format: OutFormat,
    /// None when nothing may be looked up, or nothing has to be.
    client: Option<Client>,
}

/// The options that are small languages of their own.
struct Lines {
    filter: Option<Filter<Column>>,
    order: Option<SortOrder>,
    columns: Option<TableColumns>,
    search: Option<hgvs_sh::vcf::session::Search>,
}

impl Lines {
    /// Whether the output, the filter or the sort needs a reply.
    fn look_up(&self) -> bool {
        self.search.as_ref().map_or_else(
            || {
                self.columns
                    .as_ref()
                    .is_none_or(|columns| columns::needs_lookup(columns).is_some())
            },
            |search| search.gene(),
        ) || self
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
        let selection = match self.prepare_selection(&cli, flag_format, &lines) {
            Ok(selection) => selection,
            Err(code) => return Ok(code),
        };
        let out_format = selection.out_format;
        let json = selection.json_stderr;
        if let Some(code) = self.check_output_conflict(&lines, out_format, json) {
            return Ok(code);
        }
        if self.counts || lines.search.is_some() {
            return self.run_report(selection, lines);
        }
        let to_file = self.output.is_some();

        let keep_header = out_format == OutFormat::Vcf;
        let input = VcfStream::source(
            &self.input,
            self.pipe(),
            keep_header,
            &signals::is_interrupted,
        );
        let mut input = match input {
            Ok(input) => input,
            Err(err) => return Ok(report_input_error(&self.input, err, json, to_file)),
        };
        if let Some(build) = &self.force_assembly {
            input.header_mut().read_as(build);
        }
        if let Err(message) = Self::settle_build(input.header_mut(), &selection) {
            return Ok(report(
                json,
                2,
                &ErrorEnvelope::new("unsupported_assembly", &message),
            ));
        }
        let reads = Reads {
            filter: lines.filter.as_ref(),
            order: lines.order.as_ref(),
            columns: lines.columns.as_ref(),
        };
        let chosen = self.sample.as_deref();
        let assembly = selection.explicit_assembly.then_some(&*selection.assembly);
        let cast = match input.cast(
            reads,
            chosen,
            assembly,
            &self.people.roles(),
            self.people.ped(),
        ) {
            Ok(cast) => cast,
            Err(message) => return Ok(report(json, 2, &ErrorEnvelope::new("usage", &message))),
        };
        let sink = match self.output.as_deref() {
            None => OutputSink::Writer(crate::terminal::vcf(out_format)),
            Some(path) => match file(path) {
                Ok(sink) => sink,
                Err(err) => return Ok(report_output_file_error(path, &err, json)),
            },
        };

        let run = Run {
            assembly: selection.assembly,
            transcripts: selection.transcripts,
            fields: selection.fields,
            out_format: match out_format {
                OutFormat::Ndjson => Format::Ndjson,
                OutFormat::Vcf => Format::Vcf,
                OutFormat::Tsv => Format::Tsv,
                OutFormat::Xlsx => Format::Xlsx,
            },
            filter: lines.filter,
            order: lines.order,
            columns: lines.columns,
            keep_unknown: self.keep_unknown,
            left_out_by_share: self.left_out_by_share,
            may_wait: !self.input.is_file(),
        };
        let flags = VcfFlags {
            fail_on_item_error: self.fail_on_item_error,
            json,
            quiet: cli.quiet,
        };
        match flags.execute(run, input, selection.client.as_ref(), Some(&cast), sink) {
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

    fn pipe(&self) -> Option<Box<dyn io::Read>> {
        (self.input == Path::new("-"))
            .then(|| Box::new(signals::interruptible_stdin()) as Box<dyn io::Read>)
    }

    /// Both readers have already applied any explicit override to the header.
    fn settle_build(header: &Header, selection: &PreparedSelection) -> Result<(), String> {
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

    /// The filter, the sort and the columns, before anything else happens.
    fn read_lines(&self, json: bool) -> Result<Lines, ExitCode> {
        let usage = |message: &str| report(json, 2, &ErrorEnvelope::new("usage", message));
        let refuse = |message: Option<String>| match message.filter(|_| self.no_lookup) {
            Some(message) => Err(usage(&message)),
            None => Ok(()),
        };
        let line = self.filter.as_ref();
        let filter = line.map(|line| filter::read(line, json)).transpose()?;
        if self.left_out_by_share
            && let Some(line) = &filter
        {
            hgvs_sh::vcf::check_share_filter(line).map_err(usage)?;
        }
        let search = self
            .why
            .as_deref()
            .map(hgvs_sh::vcf::session::Search::new)
            .transpose()
            .map_err(|fault| usage(&fault.message))?;
        if search.is_none() {
            refuse(filter.as_ref().and_then(filter::needs_lookup))?;
        }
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
            search,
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
        let workbook = self
            .output
            .as_deref()
            .is_some_and(|p| Format::for_path(p) == Format::Xlsx);
        if workbook
            && (self.counts
                || self.why.is_some()
                || self.out_format.is_some_and(|f| f != OutFormat::Xlsx))
        {
            let message = "An .xlsx file holds the rows of an Excel table. Choose another output name or leave out the other format.";
            return Err(report(early, 2, &ErrorEnvelope::new("usage", message)));
        }
        let format = self.out_format.or(workbook.then_some(OutFormat::Xlsx));
        let conflict = match (format, flag_format) {
            (Some(OutFormat::Xlsx), Some(OutputFormat::Tsv)) => Some(("--tsv", "xlsx")),
            (Some(OutFormat::Xlsx), Some(OutputFormat::Json)) => Some(("--json", "xlsx")),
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
        let out_format = format.unwrap_or(match resolved.format {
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
            let client =
                client.map_err(|error| report(json_stderr, exit_code(&error), &error.body))?;
            resolved
                .check_selection(&client)
                .map_err(|err| report(json_stderr, setting_exit_code(&err), &err.failure.body))?;
            Some(client)
        };
        Ok(PreparedSelection {
            assembly: resolved.assembly,
            // A saved default says nothing about this file. Only a flag on the
            // command vouches for a file that does not name its own build.
            explicit_assembly: resolved.assembly_origin == SettingOrigin::Flag,
            transcripts: self.transcripts.clone(),
            fields,
            json_stderr,
            json_report: resolved.format == OutputFormat::Json,
            out_format,
            client,
        })
    }

    fn check_output_conflict(
        &self,
        lines: &Lines,
        out_format: OutFormat,
        json: bool,
    ) -> Option<ExitCode> {
        let wrong = if out_format == OutFormat::Xlsx
            && self.output.is_none()
            && crate::terminal::stdout_is_terminal()
        {
            Some(
                "Save the Excel workbook with -o findings.xlsx or redirect standard output to a file.",
            )
        } else if lines.order.is_some() && out_format == OutFormat::Vcf {
            Some(SORTED_VCF)
        } else {
            let is_table = matches!(out_format, OutFormat::Tsv | OutFormat::Xlsx);
            (lines.columns.is_some() && !is_table).then_some(COLUMNS_ELSEWHERE)
        };
        if let Some(message) = wrong {
            return Some(report(json, 2, &ErrorEnvelope::new("usage", message)));
        }
        let message = super::input::output_conflict(&self.input, self.output.as_deref())?;
        Some(report(json, 2, &ErrorEnvelope::new("usage", &message)))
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

fn report_input_error(path: &Path, err: InputError, json: bool, to_file: bool) -> ExitCode {
    let (code, kind, message) = match err {
        InputError::Cancelled => return report_vcf_sigint(json, 1, 0, 0, to_file),
        InputError::Open(err) => (
            2,
            "usage",
            format!(
                "Cannot read VCF '{}': {err}. Check the path and permissions.",
                shown_path(path)
            ),
        ),
        InputError::Directory => (
            2,
            "usage",
            format!(
                "Cannot read VCF '{}': path is a directory. Pass a VCF file or '-'.",
                shown_path(path)
            ),
        ),
        InputError::Prefix(err) => (5, "io_error", format!("Failed to read input: {err}")),
        InputError::Header(err) => (5, "io_error", format!("Failed to read VCF header: {err}")),
        InputError::Invalid(message) => (2, "invalid_vcf", message),
    };
    report(json, code, &ErrorEnvelope::new(kind, &message))
}

struct VcfFlags {
    fail_on_item_error: bool,
    json: bool,
    quiet: bool,
}

impl VcfFlags {
    fn execute(
        &self,
        run: Run,
        mut input: VcfStream,
        client: Option<&Client>,
        cast: Option<&Cast>,
        sink: OutputSink<'_>,
    ) -> io::Result<ExitCode> {
        let looks_up = client.is_some();
        if let Some(client) = client {
            input = input.with_client(client);
        }
        let hides_unknown = run.filter.is_some() && !run.keep_unknown;
        let _active = client.map(signals::watch);
        let mut progress = Progress::for_vcf(self.quiet, None);
        let result =
            input.process(
                run,
                cast,
                sink,
                &signals::is_interrupted,
                &mut |event| match event {
                    Event::Tick(done, refused) => progress.tick(done, refused),
                    Event::Batch(done, refused) => progress.update(done, refused),
                    Event::Writing => progress.clear_before_stdout(),
                    Event::Sorting | Event::Finishing => progress.clear(),
                },
            );
        match result {
            Ok(summary) => Ok(self.finish(&summary, looks_up, hides_unknown)),
            Err(Stop::Write(err)) => Err(err),
            Err(Stop::Workbook(message)) => {
                Ok(report(self.json, 2, &ErrorEnvelope::new("xlsx", &message)))
            }
            Err(Stop::Sorting { written, total }) => {
                Ok(report_stopped_sort(self.json, written, total))
            }
            Err(Stop::Rows {
                cause,
                restart,
                first_unfinished,
                refused,
                faults,
                destination,
            }) => Ok(self.report_interruption(
                cause,
                first_unfinished,
                refused,
                faults,
                destination,
                restart,
            )),
        }
    }

    fn finish(&self, summary: &Summary, looks_up: bool, hides_unknown: bool) -> ExitCode {
        let code = if summary.faults() > 0 {
            4
        } else if summary.has_too_many_misfits()
            || (self.fail_on_item_error && summary.refused() > 0)
        {
            1
        } else {
            0
        };

        if self.quiet {
            say_even_when_quiet(summary, hides_unknown, self.json);
        } else if self.json {
            stderr::write_json(summary);
        } else {
            for line in summary.lines(looks_up, hides_unknown) {
                stderr::write_line(&line);
            }
        }
        ExitCode::from(code)
    }

    fn report_interruption(
        &self,
        cause: Cause,
        first_unfinished: usize,
        refused: usize,
        faults: usize,
        destination: Destination,
        restart: Option<&str>,
    ) -> ExitCode {
        let (code, mut body) = match cause {
            Cause::Cancelled if restart.is_some() => (
                130,
                ErrorEnvelope::new("interrupted", "Interrupted by Ctrl-C."),
            ),
            Cause::Cancelled if destination == Destination::Sorted => {
                return report_stopped_sort(self.json, 0, 0);
            }
            Cause::Cancelled => {
                return report_vcf_sigint(
                    self.json,
                    first_unfinished,
                    refused,
                    faults,
                    destination == Destination::File,
                );
            }
            Cause::Read(err) => (
                5,
                ErrorEnvelope::new("io_error", &format!("Failed to read input: {err}")),
            ),
            Cause::Invalid(message) => (2, ErrorEnvelope::new("invalid_vcf", &message)),
            Cause::Lookup {
                failure,
                missing_frequencies,
            } => {
                let code = exit_code(&failure);
                let mut body = *failure.body;
                if let Some((assembly, holding)) = missing_frequencies {
                    body.error.message = if holding.is_empty() {
                        "The service has no gnomAD frequencies.".to_owned()
                    } else {
                        format!(
                            "The service has gnomAD's frequencies for {} only, and this is {assembly}.",
                            holding.join(" and ")
                        )
                    };
                }
                (code, body)
            }
        };
        let note = match destination {
            Destination::Writer => None,
            Destination::Sorted => Some(NOTHING_SORTED),
            Destination::File => Some(NO_FILE),
        };
        if let Some(note) = note {
            let said = &mut body.error.message;
            if !said.ends_with(['.', '?', '!']) {
                said.push('.');
            }
            said.push(' ');
            said.push_str(note);
        }
        if let Some(restart) = restart {
            body.error.message.push(' ');
            body.error.message.push_str(restart);
        }
        let body = &body;

        if restart.is_none() && (destination == Destination::Sorted || first_unfinished == 1) {
            return report(self.json, code, body);
        }
        if self.json {
            let payload = InterruptedVcfError {
                body,
                first_unfinished,
                failed: refused,
                faults,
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
                refused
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

/// Annotate rows that a test writes, after the header.
#[cfg(test)]
pub(super) fn run_from_pipe(
    client: Client,
    filter: Option<&str>,
    may_wait: bool,
    rows: Box<dyn io::Read>,
    out: Box<dyn io::Write>,
) -> io::Result<ExitCode> {
    let run = Run {
        assembly: "GRCh38".to_owned(),
        transcripts: Transcripts::default(),
        fields: vec!["clinvar".to_owned()],
        out_format: Format::Ndjson,
        filter: filter.map(|line| filter::read(line, true).expect("a filter that can be read")),
        columns: None,
        order: None,
        keep_unknown: false,
        left_out_by_share: false,
        may_wait,
    };
    let header =
        "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
    let input = VcfStream::source(
        Path::new("-"),
        Some(Box::new(io::Read::chain(header.as_bytes(), rows))),
        false,
        &|| false,
    )
    .expect("valid header");
    let flags = VcfFlags {
        fail_on_item_error: false,
        json: true,
        quiet: true,
    };
    flags.execute(
        run,
        input,
        Some(&client),
        None,
        OutputSink::Writer(io::BufWriter::new(out)),
    )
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
        warnings_left_out: Option<&'a str>,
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
        warnings_left_out: summary.warnings_left_out.as_deref(),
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
    lines.extend(said.warnings_left_out.map(str::to_owned));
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
