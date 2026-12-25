//! `hgvs table`: give a table of variants back with our columns behind it.

use super::{
    Options, connect_with_batch_size,
    excel::{self, Book},
    exit_code,
    progress::Progress,
    report, resolve_settings, setting_exit_code, signals, stderr,
    vcf::report_output_file_error,
};
use clap::Args;
use hgvs_excel::Workbook;
use hgvs_sh::{
    BatchItem, BatchRequest, Client, ClientOptions, ErrorEnvelope, Failure, OutputFormat,
    SearchBatchRequest, SettingOrigin, shown_path,
    table::{
        Asker, Choice, Choices, Finished, Holds, LeftOut, Need, Questions, Replies, Sheet, Stage,
        Wish,
    },
};
use std::{
    fmt::Write as _,
    fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

const NO_FORMAT: &str = "hgvs table gives back the same kind of table that it reads. Leave out --json, --tsv and --format.";

#[derive(Args)]
pub(super) struct Table {
    /// Excel, CSV or TSV file with a variant in each row, or '-' for standard input, such as a pasted table.
    #[arg(value_name = "FILE")]
    input: PathBuf,
    /// Gene or transcript such as BRAF or NM_004333.6, for the rows that name none. Use it only for a table about one gene.
    #[arg(long, value_name = "NAME")]
    on: Option<String>,
    /// Sheet of an Excel file, by its name or its number. Otherwise it is the one with the most DNA changes.
    #[arg(long, value_name = "SHEET")]
    sheet: Option<String>,
    /// Column with the gene, by its heading, its number or its letter.
    #[arg(long, value_name = "COLUMN")]
    gene_column: Option<String>,
    /// Column with the transcript.
    #[arg(long, value_name = "COLUMN")]
    transcript_column: Option<String>,
    /// Column with the DNA change.
    #[arg(long, value_name = "COLUMN")]
    dna_column: Option<String>,
    /// Column with the protein change.
    #[arg(long, value_name = "COLUMN")]
    protein_column: Option<String>,
    /// Column with the table's own classification, to compare with ClinVar.
    #[arg(long, value_name = "COLUMN")]
    class_column: Option<String>,
    /// Row with the headings, counted from 1.
    #[arg(long, value_name = "ROW")]
    header_row: Option<usize>,
    /// Show the columns and the names that would be sent, and send nothing.
    #[arg(long)]
    dry_run: bool,
    /// Write the table to FILE instead of stdout. An Excel file comes back as one if FILE ends in .xlsx or .xlsm, and as text otherwise. The file appears when it is whole.
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: Option<PathBuf>,
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    assembly: Option<String>,
    /// Exit 1 after writing the table if any row couldn't be read.
    #[arg(long)]
    fail_on_item_error: bool,
}

fn usage(message: &str) -> ExitCode {
    report(false, 2, &ErrorEnvelope::new("usage", message))
}

fn report_table_sigint(at: usize) -> ExitCode {
    report(
        false,
        130,
        &ErrorEnvelope::new(
            "interrupted",
            &format!("stopped before input {at}. No table was written."),
        ),
    )
}

fn say(quiet: bool, line: &str) {
    if quiet {
        return;
    }
    stderr::write_line(line);
}

/// Today, in UTC.
fn today() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let days = i64::try_from(since.as_secs() / 86_400).unwrap_or_default();
    let (year, month, day) = hgvs_excel::civil(days);
    format!("{year}-{month:02}-{day:02}")
}

fn read_stdin() -> io::Result<Vec<u8>> {
    let mut input = signals::interruptible_stdin();
    let (mut bytes, mut part) = (Vec::new(), vec![0; 64 * 1024]);
    loop {
        if signals::is_interrupted() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match input.read(&mut part) {
            Ok(0) => return Ok(bytes),
            Ok(count) => bytes.extend_from_slice(part.get(..count).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
        }
    }
}

/// Why the run ends before there is a table.
enum Stop {
    Service(Failure),
    Interrupted(usize),
}

/// Sends what the table needs, until nothing is left to ask.
struct Lookup<'a> {
    client: &'a Client,
    progress: Progress,
    /// How many names of the table have an answer.
    done: usize,
    refused: usize,
}

impl Lookup<'_> {
    fn stop(&self, failure: Failure) -> Stop {
        if signals::is_interrupted() {
            Stop::Interrupted(self.done + 1)
        } else {
            Stop::Service(failure)
        }
    }

    fn run(&mut self, questions: &Questions) -> Result<Replies, Stop> {
        let _active = signals::watch(self.client);
        let mut replies = Replies::new(today());
        while let Some(need) = questions.next(&replies) {
            self.ask(need, &mut replies)?;
        }
        self.progress.clear();
        Ok(replies)
    }

    fn ask(&mut self, need: Need, replies: &mut Replies) -> Result<(), Stop> {
        let assembly = need.assembly.as_str();
        match need.stage {
            Stage::Service => {
                let info = self.client.info().map_err(|failure| self.stop(failure))?;
                replies.hear(&info);
            }
            Stage::Names | Stage::OtherTranscripts | Stage::OtherBuild => {
                let request = SearchBatchRequest::new(&need.texts).assembly(assembly);
                let items = self.client.search_batch(request);
                for (name, item) in need.texts.iter().zip(items) {
                    let item = item.map_err(|failure| self.stop(failure))?;
                    if need.stage == Stage::Names {
                        self.done += 1;
                        self.refused += usize::from(matches!(item, BatchItem::Error { .. }));
                        self.progress.update(self.done, self.refused);
                    }
                    replies.named(assembly, name.clone(), item);
                }
            }
            Stage::Frequencies | Stage::Transcripts => {
                let request = BatchRequest::new(&need.texts)
                    .assembly(assembly)
                    .transcripts(need.transcripts())
                    .fields(&need.fields());
                let items = self.client.annotate_batch(request);
                for (place, item) in need.texts.iter().zip(items) {
                    let item = item.map_err(|failure| self.stop(failure))?;
                    replies.placed(need.stage, assembly, place.clone(), item);
                }
            }
            Stage::Genes => {
                for gene in &need.texts {
                    let found = self.client.gene_transcripts(gene, assembly);
                    let found = found.map_err(|failure| self.stop(failure))?;
                    replies.listed(assembly, gene.clone(), found);
                }
            }
        }
        Ok(())
    }
}

impl Table {
    pub(super) fn run(
        self,
        cli: Options,
        flag_format: Option<OutputFormat>,
    ) -> io::Result<ExitCode> {
        if flag_format.is_some() {
            return Ok(usage(NO_FORMAT));
        }
        if let Some(message) = self.output_conflict() {
            return Ok(usage(&message));
        }
        let quiet = cli.quiet;
        let options = self.client_options(cli);
        let resolved = match resolve_settings(&[(&options, SettingOrigin::Flag)], &[]) {
            Ok(resolved) => resolved,
            Err(error) => {
                return Ok(report(
                    false,
                    setting_exit_code(&error),
                    &error.failure.body,
                ));
            }
        };
        let (sheet, book) = match self.read(&resolved.assembly) {
            Ok(read) => read,
            Err(code) => return Ok(code),
        };
        let questions = Questions::read(&sheet, &self.choices(), &resolved.assembly);
        if let Some(refusal) = questions.refusal() {
            return Ok(usage(&refusal.advice(Asker::Command)));
        }
        let book = book.as_ref();
        if let Some(Err(message)) = book.map(|book| book.check_room(&questions)) {
            return Ok(usage(&message));
        }
        say_columns(&sheet, &questions, book, quiet, self.dry_run);
        for note in book.map(|book| book.notes(&questions)).unwrap_or_default() {
            say(quiet && !note.is_missing, &note.text);
        }
        if self.dry_run {
            show_names(&questions)?;
            say(quiet, "Nothing was sent.");
            return Ok(ExitCode::SUCCESS);
        }
        let batch_size_name = match resolved.batch_size_origin {
            SettingOrigin::Profile | SettingOrigin::File => "batch_size or HGVS_BATCH_SIZE",
            _ => "HGVS_BATCH_SIZE",
        };
        let client = match connect_with_batch_size(&resolved, batch_size_name) {
            Ok(client) => client,
            Err(failure) => return Ok(report(false, exit_code(&failure), &failure.body)),
        };
        let mut lookup = Lookup {
            client: &client,
            progress: Progress::for_batch(quiet, Some(questions.names().len())),
            done: 0,
            refused: 0,
        };
        let replies = match lookup.run(&questions) {
            Ok(replies) => replies,
            Err(Stop::Interrupted(at)) => {
                lookup.progress.clear();
                return Ok(report_table_sigint(at));
            }
            Err(Stop::Service(mut failure)) => {
                lookup.progress.clear();
                let code = exit_code(&failure);
                failure.body.error.message += " No table was written.";
                return Ok(report(false, code, &failure.body));
            }
        };
        let filled = questions.fill(&sheet, &replies);
        let sheet = if self.output.is_none() {
            sheet.for_display()
        } else {
            sheet
        };
        let done = match book {
            Some(book) => book.finish(filled, &questions, &sheet),
            None => Ok(filled.as_text(&sheet)),
        };
        let done = match done {
            Ok(done) => done,
            Err(message) => {
                let error = ErrorEnvelope::new("io_error", &message);
                return Ok(report(false, 5, &error));
            }
        };
        if signals::is_interrupted() {
            return Ok(report_table_sigint(lookup.done + 1));
        }
        let has_gnomad = replies.has_frequencies(&resolved.assembly);
        self.write(
            &done,
            book,
            quiet,
            &resolved.assembly,
            has_gnomad == Some(true),
        )
    }

    /// What the options say, which holds for the whole sheet.
    fn choices(&self) -> Choices {
        Choices::Whole(Wish {
            columns: Choice {
                gene: self.gene_column.clone(),
                transcript: self.transcript_column.clone(),
                dna: self.dna_column.clone(),
                protein: self.protein_column.clone(),
                class: self.class_column.clone(),
                header_row: self.header_row,
            },
            on: self.on.clone(),
            assembly: self.assembly.clone(),
        })
    }

    fn client_options(&self, cli: Options) -> ClientOptions {
        ClientOptions {
            allow_insecure_http: cli.allows_insecure_http(),
            url: cli.url,
            config: cli.config,
            profile: cli.profile,
            assembly: self.assembly.clone(),
            parallel: cli.parallel,
            max_retries: cli.max_retries,
            timeout_ms: cli.timeout,
            ..ClientOptions::default()
        }
    }

    fn output_conflict(&self) -> Option<String> {
        let to = self.output.as_deref()?;
        if to.is_dir() {
            return Some(format!(
                "Cannot write output to '{}': path is a directory.",
                shown_path(to)
            ));
        }
        let same = self.input == to || same_file::is_same_file(&self.input, to).unwrap_or(false);
        (self.input != Path::new("-") && same).then(|| {
            format!(
                "Output path '{}' (-o) must not overwrite the input file. Choose a different path.",
                shown_path(to)
            )
        })
    }

    fn read(&self, build: &str) -> Result<(Sheet, Option<Book>), ExitCode> {
        let bytes = if self.input == Path::new("-") {
            if io::stdin().is_terminal() {
                return Err(usage(
                    "No table on standard input. Name a file, or pipe a table to `hgvs table -`.",
                ));
            }
            read_stdin().map_err(|error| {
                if signals::is_interrupted() {
                    return report_table_sigint(1);
                }
                report(
                    false,
                    5,
                    &ErrorEnvelope::new("io_error", &format!("Failed to read input: {error}")),
                )
            })?
        } else {
            fs::read(&self.input).map_err(|error| {
                usage(&format!(
                    "Cannot read table '{}': {error}. Check the path and permissions.",
                    shown_path(&self.input)
                ))
            })?
        };
        let is_csv = self
            .input
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("csv"));
        let to = self.output.as_deref();
        if Workbook::is_one(&bytes) {
            let opened = Book::open(bytes, self.sheet.as_deref(), to, build);
            let (book, sheet) = opened.map_err(|message| usage(&message))?;
            return Ok((sheet, Some(book)));
        }
        if self.sheet.is_some() {
            return Err(usage("Only an Excel file has sheets. Leave out --sheet."));
        }
        if to.is_some_and(excel::is_named_so) {
            return Err(usage(
                "A text table can't become an Excel file. Name the output .csv or .tsv.",
            ));
        }
        let sheet = Sheet::read(bytes, if is_csv { b',' } else { b'\t' });
        let mut sheet = sheet.map_err(usage)?;
        while sheet.look(usize::MAX) {}
        Ok((sheet, None))
    }

    fn write(
        &self,
        done: &Finished,
        book: Option<&Book>,
        quiet: bool,
        build: &str,
        has_gnomad: bool,
    ) -> io::Result<ExitCode> {
        let to = self.output.as_deref();
        let written = match to {
            None => crate::terminal::sheet(&done.bytes),
            Some(path) => super::output::file(path).and_then(|mut sink| {
                sink.write_all(&done.bytes)?;
                sink.commit()
            }),
        };
        match (written, to) {
            (Err(error), Some(path)) => return Ok(report_output_file_error(path, &error, false)),
            (Err(error), None) => return Err(error),
            (Ok(()), _) => {}
        }
        let tally = &done.tally;
        say(quiet, &tally.line());
        let place = |number| excel::column(number, book);
        for remark in tally.remarks(build, has_gnomad, Asker::Command, place) {
            // Wrong bases are said in any case, as for a list.
            say(quiet && !remark.is_warning, &remark.text);
        }
        let fails = tally.misfits.fails();
        if tally.faults > 0 {
            return Ok(ExitCode::from(4));
        }
        let fail = fails || self.fail_on_item_error && tally.not_read > 0;
        Ok(ExitCode::from(u8::from(fail)))
    }
}

/// Which columns were taken, in one line for each table.
fn say_columns(
    sheet: &Sheet,
    questions: &Questions,
    book: Option<&Book>,
    quiet: bool,
    is_last: bool,
) {
    for table in questions.tables(sheet) {
        let mut line = book.map_or_else(String::new, |book| format!("Sheet: '{}'. ", book.name()));
        let _ = write!(line, "Headings: row {}.", table.header_row);
        for (what, heading, number) in table.columns {
            let number = excel::column(number, book);
            let _ = write!(line, " {}: '{heading}' ({number}).", what.name());
        }
        say(quiet, &line);
        for LeftOut {
            heading,
            number,
            holds,
        } in table.left_out
        {
            let number = excel::column(number, book);
            let what = match holds {
                Holds::Open => "wasn't looked up or compared.".to_owned(),
                Holds::Dna => format!(
                    "also holds DNA changes, and they weren't looked up. Take it with --dna-column {number}."
                ),
                Holds::Protein => format!(
                    "also holds protein changes. They weren't sent, only compared. Take it with --protein-column {number}."
                ),
                // Whether they can be compared shows only with the answers.
                Holds::Place if !is_last => continue,
                Holds::Place => "holds places in the genome. They are never sent.".to_owned(),
            };
            // What was compared, each row says itself.
            let is_missing = matches!(holds, Holds::Open | Holds::Dna);
            say(
                quiet && !is_missing,
                &format!("'{heading}' ({number}) {what}"),
            );
        }
    }
}

fn show_names(questions: &Questions) -> io::Result<()> {
    let mut out = crate::terminal::out(hgvs_sh::OutputFormat::Tsv);
    writeln!(out, "row\tname\tnote")?;
    for (row, asked) in questions.rows() {
        for one in asked {
            let name = one.name.as_deref().unwrap_or_default();
            writeln!(out, "{row}\t{name}\t{}", one.refusal().unwrap_or_default())?;
        }
    }
    out.flush()
}
