//! `hgvs table`: give a table of variants back with our columns behind it.

use super::{
    Options, connect_with_batch_size, exit_code, progress::Progress, report, resolve_settings,
    setting_exit_code, signals, stderr, vcf::report_output_file_error,
};
use clap::Args;
use hgvs_sh::{
    Cancel, ClientOptions, ErrorEnvelope, OutputFormat, SettingOrigin, TableCommand, TableOptions,
    shown_path,
    table::{Asker, Choice, Holds, Plan, Questions, Wish},
};
use std::{
    fmt::Write as _,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const NO_FORMAT: &str = "hgvs table gives back the same kind of table that it reads. Leave out --json, --tsv and --format.";

#[derive(Args)]
pub(super) struct Table {
    /// Excel, CSV, TSV or JSON Lines file with a variant in each row, or '-' for standard input, such as a pasted table.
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
    /// Add hgvs_address with the service's path for each variant.
    #[arg(long)]
    address: bool,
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

impl Table {
    pub(super) fn run(
        self,
        cli: Options,
        flag_format: Option<OutputFormat>,
    ) -> io::Result<ExitCode> {
        if flag_format.is_some() {
            return Ok(usage(NO_FORMAT));
        }
        if let Some(message) = super::input::output_conflict(&self.input, self.output.as_deref()) {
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
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let _active = signals::on_interrupt(move || stop.cancel());
        let options = TableOptions {
            sheet: self.sheet.clone(),
            wish: self.choices(resolved.assembly_origin != SettingOrigin::Default),
            address: self.address,
            assembly: Some(resolved.assembly.clone()),
            cancel,
        };
        let mut table = match self.read(options) {
            Ok(table) => table,
            Err(code) => return Ok(code),
        };
        let (book, count) = match self.describe(&mut table, quiet) {
            Ok(details) => details,
            Err(error) if error.code() == "cancelled" => return Ok(report_table_sigint(1)),
            Err(error) => return Ok(usage(&error.to_string())),
        };
        if self.dry_run {
            if let Ok(questions) = table.questions() {
                show_names(questions)?;
            }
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
        let mut progress = Progress::for_batch(quiet, Some(count));
        let mut done = 0;
        let answer = table.annotate_with(&client, |n, refused| {
            done = n;
            progress.update(n, refused);
        });
        progress.clear();
        if let Err(error) = answer {
            if error.code() == "cancelled" || signals::is_interrupted() {
                return Ok(report_table_sigint(done + 1));
            }
            if let Some(mut failure) = error.service {
                let code = exit_code(&failure);
                failure.body.error.message += " No table was written.";
                return Ok(report(false, code, &failure.body));
            }
            return Ok(report(
                false,
                4,
                &ErrorEnvelope::new(error.code(), &error.to_string()),
            ));
        }
        self.write(&mut table, book, quiet, &resolved.assembly, done)
    }

    fn describe(
        &self,
        table: &mut TableCommand,
        quiet: bool,
    ) -> Result<(bool, usize), hgvs_sh::TableError> {
        let plan = table.plan()?;
        say_columns(&plan, quiet, self.dry_run);
        book_notes(&plan, quiet);
        match plan.to_send.numbers {
            0 => {}
            1 => say(quiet, "1 rs number goes to the service with its change."),
            count => say(
                quiet,
                &format!("{count} rs numbers go to the service with their changes."),
            ),
        }
        Ok((!plan.sheets.is_empty(), plan.to_send.texts))
    }

    /// What the options say, which holds for the whole sheet.
    fn choices(&self, configured: bool) -> Wish {
        Wish {
            columns: Choice {
                gene: self.gene_column.clone(),
                transcript: self.transcript_column.clone(),
                dna: self.dna_column.clone(),
                protein: self.protein_column.clone(),
                class: self.class_column.clone(),
                header_row: self.header_row,
                ..Choice::default()
            },
            on: self.on.clone(),
            assembly: self.assembly.clone(),
            configured,
        }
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

    fn read(&self, options: TableOptions) -> Result<TableCommand, ExitCode> {
        let stdin = self.input == Path::new("-");
        if stdin && io::stdin().is_terminal() {
            return Err(usage(
                "No table on standard input. Name a file, or pipe a table to `hgvs table -`.",
            ));
        }
        let input = (!stdin).then_some(self.input.as_path());
        let opened = TableCommand::open(options, input, self.output.clone());
        opened.map_err(|error| match error.code() {
            "cancelled" => report_table_sigint(1),
            "io_error" if stdin => report(
                false,
                5,
                &ErrorEnvelope::new("io_error", &format!("Failed to read input: {error}")),
            ),
            "io_error" => usage(&format!(
                "Cannot read table '{}': {error}. Check the path and permissions.",
                shown_path(&self.input)
            )),
            _ => usage(&error.to_string()),
        })
    }

    fn write(
        &self,
        table: &mut TableCommand,
        book: bool,
        quiet: bool,
        build: &str,
        done: usize,
    ) -> io::Result<ExitCode> {
        let to = self.output.as_deref();
        let finished = match table.write() {
            Ok(finished) => finished,
            Err(error) if error.code() == "cancelled" => return Ok(report_table_sigint(done + 1)),
            Err(error) => {
                if let Some(path) = to
                    && error.code() == "io_error"
                {
                    return Ok(report_output_file_error(
                        path,
                        &io::Error::other(error),
                        false,
                    ));
                }
                return Ok(report(
                    false,
                    5,
                    &ErrorEnvelope::new("io_error", &error.to_string()),
                ));
            }
        };
        if to.is_none() {
            crate::terminal::sheet(&finished.bytes)?;
        }
        let has_gnomad = table.has_frequencies(build);
        let tally = &finished.tally;
        say(quiet, &tally.line());
        let place = |number| TableCommand::place(number, book);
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

fn book_notes(plan: &Plan<'_>, quiet: bool) {
    if let Some(tab) = plan.sheets.iter().find(|tab| tab.is_taken && tab.is_hidden) {
        say(
            quiet,
            &format!("Sheet '{}' is hidden in the file.", tab.name),
        );
    }
    for tab in plan.sheets.iter().filter(|tab| !tab.is_taken) {
        let (name, count) = (tab.name, tab.changes.unwrap_or_default());
        if count == 0 {
            continue;
        }
        let cells = if count == 1 { "cell" } else { "cells" };
        let quote = if name.chars().all(char::is_alphanumeric) {
            ""
        } else {
            "'"
        };
        say(
            false,
            &format!(
                "Sheet '{name}' also holds DNA changes, in {count} {cells}. Take it with --sheet {quote}{name}{quote}."
            ),
        );
    }
    match plan.hidden_rows {
        0 => {}
        1 => say(
            quiet,
            "1 row with a variant is hidden, and it was looked up too.",
        ),
        count => say(
            quiet,
            &format!("{count} rows with a variant are hidden, and they were looked up too."),
        ),
    }
}

/// Which columns were taken, in one line for each table.
fn say_columns(plan: &Plan<'_>, quiet: bool, is_last: bool) {
    let book = plan.sheets.iter().find(|tab| tab.is_taken);
    for table in &plan.tables {
        let mut line = book.map_or_else(String::new, |tab| format!("Sheet: '{}'. ", tab.name));
        let _ = write!(line, "Headings: row {}.", table.header_row);
        for used in &table.columns {
            let _ = write!(
                line,
                " {}: '{}' ({}).",
                used.of.name(),
                used.column.heading,
                used.column.column
            );
        }
        say(quiet, &line);
        for left in &table.left_out {
            let (holds, heading, number) = (left.holds, left.column.heading, &left.column.column);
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
