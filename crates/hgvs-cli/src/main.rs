//! Look up variant descriptions and transcript placements from the command line.

mod columns;
mod config;
mod filter;
mod gene;
mod input;
mod mapping;
mod offline;
mod people;
mod progress;
mod search;
mod sheet;
mod shell;
mod signals;
mod sort;
mod table;
mod terminal;
#[cfg(test)]
mod trickle;
mod vcf;
mod view;

use clap::{
    ArgAction, Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum,
    builder::TypedValueParser,
};
use hgvs_sh::shown_path;
use hgvs_sh::{
    AnnotationRequest, AnnotationResult, BatchItem, BatchRequest, Client, ClientOptions, ClinVar,
    ClinVarClassification, ClinVarRecord, ErrorEnvelope, Failure, Gnomad, GnomadGroup, Misfits,
    NAMED_ONLY_FIELDS, NamePrediction, NormalizeBatchRequest, NormalizeRequest, NormalizeResult,
    OtherAssembly, OutputFormat, ParseResult, ReferenceCheck, ResolvedSettings, ServiceInfo,
    SettingFailure, SettingOrigin, Shift, TranscriptName, Transcripts, TranscriptsBatchRequest,
    TranscriptsRequest, ValidationBatchRequest, ValidationIssue, ValidationRequest,
    ValidationResult, WrongBases,
    cells::{escaped as escape_service_text, problem, sanitize},
    clinvar_month,
};
use input::{
    InputIndices, InputPlan, Inputs, PrepareContext, PreparedInputs, format_input_excerpt,
    no_variants_message,
};
use progress::Progress;
use serde::Serialize;
use std::{
    collections::VecDeque,
    env,
    io::{self, IsTerminal, Write},
    num::{NonZeroU32, NonZeroUsize},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Mutex, PoisonError},
};
use table::{TsvRow, write_tsv_error_row};
use terminal::{self as stderr, Stderr, diagnostic, report};

/// Look up variant descriptions, annotations or transcript placements.
#[derive(Parser)]
#[command(name = "hgvs", version)]
struct Cli {
    #[command(flatten)]
    options: Options,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write shell completions to stdout without contacting a service.
    #[command(after_help = offline::COMPLETIONS)]
    Completions {
        /// Shell that will load the generated script.
        #[arg(value_parser = clap::builder::PossibleValuesParser::new(["bash", "zsh", "fish", "powershell"])
             .try_map(|name: String| name.parse::<clap_complete::Shell>()))]
        shell: clap_complete::Shell,
    },
    /// Write the manual in man page format to stdout (top level or one subcommand).
    #[command(after_help = offline::MAN)]
    Man {
        /// Subcommand to print a manual page for (for example: parse, annotate, config show).
        command: Vec<String>,
    },
    /// Show the selected service's assemblies, sources, releases and request limits.
    #[command(after_help = offline::INFO)]
    Info,
    #[command(flatten)]
    Lookup(Lookup),
    /// Show ClinVar counts and highlights for a gene, or list the variants it can place.
    #[command(after_help = offline::GENE)]
    Gene(gene::GeneArgs),
    /// Annotate a local VCF file without uploading headers, IDs or sample columns.
    #[command(after_help = offline::VCF)]
    Vcf(Box<vcf::Vcf>),
    /// Browse folders and read a VCF file or a table on the screen, and look its variants up if you say so.
    #[command(after_help = offline::VIEW)]
    View(view::View),
    /// Give a table of variants back, with today's names, ClinVar and gnomAD in new columns.
    #[command(after_help = offline::TABLE)]
    Table(Box<sheet::Table>),
    /// List the fields that hgvs vcf --filter understands, each with its meaning and an example.
    #[command(after_help = offline::FILTER_FIELDS)]
    FilterFields,
    /// Explore variants interactively from a line-edited prompt.
    #[command(after_help = offline::SHELL)]
    Shell(shell::Shell),
    /// Inspect effective settings, print the config path, or write a template.
    #[command(after_help = offline::CONFIG)]
    Config(config::ConfigCmd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CliFormat {
    Text,
    Json,
    Tsv,
}

impl From<CliFormat> for OutputFormat {
    fn from(value: CliFormat) -> Self {
        match value {
            CliFormat::Text => Self::Text,
            CliFormat::Json => Self::Json,
            CliFormat::Tsv => Self::Tsv,
        }
    }
}

#[derive(Args)]
struct Options {
    /// Service base URL (HGVS_URL, default https://hgvs.sh). This build permits anonymous requests only.
    #[arg(long, global = true)]
    url: Option<String>,
    /// Allow a plain http:// address that isn't on this computer (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent.
    #[arg(long, global = true)]
    allow_insecure_http: bool,
    /// Read settings from this TOML file (HGVS_CONFIG).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Select a saved configuration profile (HGVS_PROFILE).
    #[arg(long, global = true)]
    profile: Option<String>,
    /// Concurrent requests per batch call, 1 to 64 (HGVS_PARALLEL, default up to 4).
    #[arg(long, global = true)]
    parallel: Option<NonZeroUsize>,
    /// Maximum additional attempts after a transient failure (HGVS_MAX_RETRIES, default 2).
    #[arg(long, global = true)]
    max_retries: Option<u32>,
    /// Total time in milliseconds for a lookup or batch chunk, including retries (HGVS_TIMEOUT_MS, default 30000).
    #[arg(long, global = true, value_name = "MS")]
    timeout: Option<NonZeroU32>,
    /// Output format: text, json or tsv (HGVS_FORMAT, default text).
    #[arg(long, global = true, value_name = "FORMAT", value_enum, action = ArgAction::Append)]
    format: Vec<CliFormat>,
    /// Write ordered JSON results to stdout, including batch item errors (short form of --format json).
    #[arg(long, global = true)]
    json: bool,
    /// Write tab-separated columns with a fixed header to stdout (short form of --format tsv).
    #[arg(long, global = true)]
    tsv: bool,
    /// Suppress progress and counts on stderr and completed validation results on stdout. Errors, and what the result lacks, still go to stderr.
    #[arg(short, long, global = true)]
    quiet: bool,
}

impl Options {
    /// The flag can only allow it. Without the flag the other settings decide.
    fn allows_insecure_http(&self) -> Option<bool> {
        self.allow_insecure_http.then_some(true)
    }

    fn requested_format(&self) -> Result<Option<OutputFormat>, &'static str> {
        let mut chosen: Option<OutputFormat> = None;
        let mut pick = |fmt: OutputFormat| -> Result<(), &'static str> {
            if let Some(prev) = chosen
                && prev != fmt
            {
                return Err(
                    "Two different output formats were given on one line. Choose one of text, json or tsv.",
                );
            }
            chosen = Some(fmt);
            Ok(())
        };
        for &fmt in &self.format {
            pick(fmt.into())?;
        }
        if self.json {
            pick(OutputFormat::Json)?;
        }
        if self.tsv {
            pick(OutputFormat::Tsv)?;
        }
        Ok(chosen)
    }
}

fn shift_parser() -> impl TypedValueParser<Value = Shift> {
    clap::builder::PossibleValuesParser::new(["3prime", "5prime"])
        .try_map(|value: String| value.parse::<Shift>())
}

fn par_parser() -> impl TypedValueParser<Value = hgvs_sh::ParChromosome> {
    clap::builder::PossibleValuesParser::new(["X", "Y"])
        .try_map(|value: String| value.parse::<hgvs_sh::ParChromosome>())
}

fn transcripts_parser() -> impl TypedValueParser<Value = Transcripts> {
    clap::builder::NonEmptyStringValueParser::new()
        .try_map(|value: String| value.parse::<Transcripts>())
}

#[derive(Subcommand)]
enum Lookup {
    /// Parse descriptions and show their canonical spelling without checking reference bases.
    #[command(after_help = offline::PARSE)]
    Parse(Inputs),
    /// Check syntax and, by default, the reference bases.
    #[command(after_help = offline::VALIDATE)]
    Validate {
        #[command(flatten)]
        inputs: Inputs,
        /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
        #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
        assembly: Option<String>,
        /// Compare the stated sequence with the reference (default).
        #[arg(long, conflicts_with = "no_check_ref")]
        check_ref: bool,
        /// Check the syntax alone.
        #[arg(long)]
        no_check_ref: bool,
    },
    /// Normalize the genomic description in one direction and retain its canonical allele key.
    #[command(after_help = offline::NORMALIZE)]
    Normalize {
        #[command(flatten)]
        inputs: Inputs,
        /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
        #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
        assembly: Option<String>,
        /// Request the rightmost (3prime) or leftmost (5prime) placement.
        #[arg(long, default_value = "3prime", value_parser = shift_parser())]
        shift: Shift,
    },
    /// Project a coding description to a protein, preserving uncertainty.
    #[command(name = "c-to-p", after_help = offline::C_TO_P)]
    CToP(mapping::Protein),
    /// Map genomic HGVS to coding or noncoding transcript coordinates.
    #[command(name = "g-to-c", after_help = offline::G_TO_C)]
    GToC {
        #[command(flatten)]
        mapping: mapping::Mapping,
        /// Exact transcript accession including its version. Omit for service selection.
        #[arg(long)]
        transcript: Option<String>,
    },
    /// Map coding or noncoding transcript HGVS to genomic coordinates.
    #[command(name = "c-to-g", after_help = offline::C_TO_G)]
    CToG {
        #[command(flatten)]
        mapping: mapping::Mapping,
        /// Choose X or Y for a pseudoautosomal placement.
        #[arg(long, value_parser = par_parser())]
        in_par: Option<hgvs_sh::ParChromosome>,
    },
    /// Show overlapping transcript versions in service order and any canonical names.
    #[command(after_help = offline::TRANSCRIPTS)]
    Transcripts {
        #[command(flatten)]
        inputs: Inputs,
        /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
        #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
        assembly: Option<String>,
    },
    /// Find a variant by its gene and protein change, or by the name a paper gives it.
    #[command(after_help = offline::SEARCH)]
    Search {
        #[command(flatten)]
        inputs: Inputs,
        /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
        #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
        assembly: Option<String>,
    },
    /// Look up one or more variants with transcript names, protein predictions and annotations.
    #[command(after_help = offline::ANNOTATE)]
    Annotate {
        #[command(flatten)]
        inputs: Inputs,
        /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
        #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
        assembly: Option<String>,
        /// Which transcripts to return: canonical (default), all, or a comma-separated accession list.
        #[arg(long, default_value = "canonical", value_parser = transcripts_parser())]
        transcripts: Transcripts,
        /// Reply field paths, such as summary, names,clinvar or names.protein.hgvs_p (HGVS_FIELDS). hgvs info says what each one means.
        #[arg(long, value_delimiter = ',')]
        fields: Option<Vec<String>>,
    },
}

impl Lookup {
    fn name(&self) -> &'static str {
        match self {
            Self::Parse(_) => "parse",
            Self::Validate { .. } => "validate",
            Self::Normalize { .. } => "normalize",
            Self::CToP(_) => "c-to-p",
            Self::GToC { .. } => "g-to-c",
            Self::CToG { .. } => "c-to-g",
            Self::Transcripts { .. } => "transcripts",
            Self::Search { .. } => "search",
            Self::Annotate { .. } => "annotate",
        }
    }

    fn example(&self) -> &'static str {
        lookup_example(self.name())
    }

    fn inputs_mut(&mut self) -> &mut Inputs {
        match self {
            Self::CToP(protein) => &mut protein.inputs,
            Self::GToC { mapping, .. } | Self::CToG { mapping, .. } => &mut mapping.inputs,
            Self::Parse(inputs)
            | Self::Transcripts { inputs, .. }
            | Self::Search { inputs, .. }
            | Self::Normalize { inputs, .. }
            | Self::Validate { inputs, .. }
            | Self::Annotate { inputs, .. } => inputs,
        }
    }

    fn set_input_indices(&mut self, indices: InputIndices) {
        self.inputs_mut().set_indices(indices);
    }

    fn take_inputs(&mut self) -> Inputs {
        std::mem::take(self.inputs_mut())
    }

    fn client_options(&self, cli: &Options, batch_size: Option<NonZeroUsize>) -> ClientOptions {
        let (assembly, fields) = match self {
            Self::Parse(_) => (None, None),
            Self::CToP(protein) => (protein.assembly.clone(), None),
            Self::GToC { mapping, .. } | Self::CToG { mapping, .. } => {
                (mapping.assembly.clone(), None)
            }
            Self::Validate { assembly, .. }
            | Self::Normalize { assembly, .. }
            | Self::Search { assembly, .. }
            | Self::Transcripts { assembly, .. } => (assembly.clone(), None),
            Self::Annotate {
                assembly, fields, ..
            } => (assembly.clone(), fields.clone()),
        };
        ClientOptions {
            url: cli.url.clone(),
            allow_insecure_http: cli.allows_insecure_http(),
            config: cli.config.clone(),
            profile: cli.profile.clone(),
            assembly,
            fields,
            batch_size,
            parallel: cli.parallel,
            max_retries: cli.max_retries,
            timeout_ms: cli.timeout,
            api_key: None,
        }
    }
}

/// A client whose messages name this program's own commands.
fn connect(settings: &ResolvedSettings) -> Result<Client, Failure> {
    connect_with_batch_size(settings, "--batch-size")
}

/// A client whose messages name this program's own commands and the given batch-size setting.
fn connect_with_batch_size(
    settings: &ResolvedSettings,
    batch_size: &'static str,
) -> Result<Client, Failure> {
    let client = settings.build_client()?;
    Ok(client.with_call_names(
        "hgvs search",
        "hgvs annotate",
        "hgvs c-to-p",
        "hgvs gene {}",
        batch_size,
    ))
}

fn lookup_example(command_name: &str) -> &'static str {
    match command_name {
        "parse" => "hgvs parse 'NM_004333.6:c.1799T>A'",
        "validate" => "hgvs validate 'NC_000001.11:g.942934G>T'",
        "normalize" => "hgvs normalize 'NC_000001.11:g.12722688_12722689delTT'",
        "c-to-p" => "hgvs c-to-p 'NM_004333.6:c.1799T>A'",
        "g-to-c" => "hgvs g-to-c 'NC_000007.14:g.140753336A>T' --transcript NM_004333.6",
        "c-to-g" => "hgvs c-to-g 'NM_004333.6:c.1799T>A'",
        "transcripts" => "hgvs transcripts 'NC_000001.11:g.2000000C>T'",
        "search" => "hgvs search 'BRAF V600E'",
        _ => "hgvs annotate 'chr7|140753336|A|T'",
    }
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn exit_code(failure: &Failure) -> u8 {
    let fault = failure.body.error.is_service_fault();
    match (failure.status(), failure.code()) {
        (_, "invalid_url" | "invalid_config" | "unsupported_config") => 5,
        _ if fault => 4,
        (Some(401 | 403 | 413 | 429), _) | (Some(422), "limit_exceeded" | "limit.indel_span") => 3,
        (Some(422), _) => 1,
        _ => 4,
    }
}

fn setting_exit_code(err: &SettingFailure) -> u8 {
    if err.origin == Some(SettingOrigin::Flag) {
        2
    } else {
        exit_code(&err.failure)
    }
}

trait Row {
    /// ClinVar's release, if the plain text says anything about ClinVar.
    fn clinvar_from(&self) -> Option<&str> {
        None
    }

    /// Notes for commands that promise one stdout line per name.
    fn stderr_notes(&self) -> Option<(&str, Vec<String>)> {
        None
    }

    /// What stands first in the plain text, above ClinVar's month.
    fn glance(&self, _output: &Output, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    /// The plain text. The name in it stays in its own column, whatever it holds.
    fn text(&self, command: &str, out: &mut dyn Write) -> io::Result<()>;
    fn negative(&self) -> bool {
        false
    }
}

impl Row for ServiceInfo {
    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "Server version  {}", self.version)?;
        for assembly in &self.assemblies {
            writeln!(out, "{}", assembly.name)?;
            writeln!(out, "  Sources and releases")?;
            for source in &assembly.sources {
                let release = assembly
                    .releases
                    .get(source)
                    .ok_or(io::ErrorKind::InvalidData)?;
                writeln!(out, "    {source}  {release}")?;
            }
            writeln!(out, "  Fields          {}", assembly.fields.join(", "))?;
            let catalogs = assembly.catalogs.join(", ");
            writeln!(
                out,
                "  Catalogs        {}",
                if catalogs.is_empty() {
                    "none"
                } else {
                    &catalogs
                }
            )?;
            writeln!(
                out,
                "  Ranking         {}",
                if assembly.transcript_ranking {
                    "enabled"
                } else {
                    "unavailable"
                }
            )?;
        }
        writeln!(out, "Transports      {}", self.transports.join(", "))?;
        writeln!(out, "Request limits")?;
        let limits = &self.limits;
        writeln!(out, "  max_batch_size          {}", limits.max_batch_size)?;
        writeln!(out, "  max_hgvs_len            {}", limits.max_hgvs_len)?;
        writeln!(out, "  max_indel_span          {}", limits.max_indel_span)?;
        writeln!(
            out,
            "  max_literal_insert_len  {}",
            limits.max_literal_insert_len
        )?;
        writeln!(out, "  max_body_bytes          {}", limits.max_body_bytes)?;
        if let Some(max_transcripts) = limits.max_transcripts {
            writeln!(out, "  max_transcripts         {max_transcripts}")?;
        }
        if let Some(fields) = &self.fields {
            writeln!(out, "What the fields mean")?;
            let width = fields.keys().map(String::len).max().unwrap_or_default();
            for (path, meaning) in fields {
                let path = escape_service_text(path);
                writeln!(out, "  {path:width$}  {}", escape_service_text(meaning))?;
            }
        }
        Ok(())
    }
}

fn write_name_location(loc: &hgvs_sh::NameLocation, out: &mut dyn Write) -> io::Result<()> {
    match (loc.region, loc.number, loc.total) {
        (Some(region), Some(number), Some(total)) => write!(out, "\t{region} {number}/{total}"),
        (Some(region), Some(number), None) => write!(out, "\t{region} {number}"),
        (Some(region), None, Some(total)) => write!(out, "\t{region} /{total}"),
        (Some(region), None, None) => write!(out, "\t{region}"),
        (None, Some(number), Some(total)) => write!(out, "\t{number}/{total}"),
        (None, Some(number), None) => write!(out, "\t{number}"),
        (None, None, Some(total)) => write!(out, "\t/{total}"),
        (None, None, None) => Ok(()),
    }
}

fn write_name_line(input: &str, row: &TranscriptName, out: &mut dyn Write) -> io::Result<()> {
    write!(out, "{input}\t{}\t", escape_service_text(&row.gene))?;
    match (&row.hgvs_c, &row.error) {
        (Some(hgvs_c), _) => {
            write!(out, "{}", sanitize(hgvs_c))?;
            if let Some(protein) = &row.protein {
                match (
                    protein.prediction,
                    protein.hgvs_p.as_deref(),
                    protein.error.as_ref(),
                ) {
                    (NamePrediction::Known | NamePrediction::Unknown, Some(hgvs_p), _) => {
                        write!(out, "\t{hgvs_p}")?;
                    }
                    (NamePrediction::Absent, None, _) => write!(out, "\tno protein prediction")?,
                    (NamePrediction::Refused, None, Some(error)) => {
                        write!(
                            out,
                            "\tprotein refused: {}: {}",
                            escape_service_text(&error.code),
                            escape_service_text(&problem(error))
                        )?;
                    }
                    (pred, None, _) => write!(out, "\t{pred}")?,
                    _ => {}
                }
            }
            if let Some(loc) = &row.location {
                write_name_location(loc, out)?;
            }
        }
        (None, Some(error)) => {
            write!(
                out,
                "{}\t{}: {}",
                row.transcript,
                escape_service_text(&error.code),
                escape_service_text(&problem(error))
            )?;
        }
        (None, None) => write!(out, "{}", row.transcript)?,
    }
    match (row.canonical, row.label.as_deref()) {
        (true, Some(label)) => {
            write!(out, "\t[canonical, {}]", escape_service_text(label))?;
        }
        (true, None) => write!(out, "\t[canonical]")?,
        (false, Some(label)) => write!(out, "\t[{}]", escape_service_text(label))?,
        (false, None) => {}
    }
    if let Some(chosen) = row.chosen_version.as_deref() {
        write!(out, " (NCBI chose {chosen})")?;
    }
    if let Some(partner) = &row.mane_ensembl {
        write!(out, "\t{}", sanitize(partner))?;
    }
    for warning in row.warnings() {
        write!(out, "\t{}", escape_service_text(&warning))?;
    }
    writeln!(out)
}

fn format_genes_list(genes: &[String]) -> String {
    genes
        .iter()
        .map(|g| escape_service_text(g))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Row for AnnotationResult {
    fn clinvar_from(&self) -> Option<&str> {
        self.clinvar.as_ref()?;
        self.releases.get("clinvar").map(String::as_str)
    }

    fn glance(&self, output: &Output, out: &mut dyn Write) -> io::Result<()> {
        let input = &sanitize(&self.input);
        for line in self.summary.iter().flatten() {
            let text = |text: &Option<String>| text.as_deref().map(escape_service_text);
            let command = line.command(&self.input, &self.assembly, output.names_build);
            // Each kind of text keeps its column, so what a line lacks leaves an empty one.
            let cells = [
                escape_service_text(&line.about),
                escape_service_text(&line.finding),
                joined(line.warnings.as_deref().unwrap_or_default(), " | ", ""),
                text(&line.rest).unwrap_or_default(),
                text(&line.source).unwrap_or_default(),
                command.unwrap_or_default(),
            ];
            writeln!(out, "{input}\t{}", cells.join("\t").trim_end_matches('\t'))?;
        }
        let nothing = self.nothing_found.iter().flatten().map(|one| {
            std::iter::once(&one.finding)
                .chain(one.warnings.iter().flatten())
                .chain(&one.rest)
                .chain(&one.source)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" | ")
        });
        let not_held = self.not_held.iter().flatten().map(|one| &one.finding);
        for (word, findings) in [
            ("nothing_found", nothing.collect::<Vec<_>>()),
            ("not_held", not_held.cloned().collect()),
        ] {
            if !findings.is_empty() {
                writeln!(out, "{input}\t{word}\t{}", joined(&findings, "\t", ""))?;
            }
        }
        for (path, value) in [
            ("hgvs_g", Some(&self.hgvs_g)),
            ("address", self.address.as_ref()),
        ] {
            if let Some(value) = value
                && output.annotate_fields.iter().any(|field| field == path)
            {
                writeln!(out, "{input}\t{}", escape_service_text(value))?;
            }
        }
        Ok(())
    }

    fn text(&self, command: &str, out: &mut dyn Write) -> io::Result<()> {
        let input = &sanitize(&self.input);
        if command == "transcripts" {
            let release = self
                .releases
                .get("names")
                .ok_or(io::ErrorKind::InvalidData)?;
            writeln!(
                out,
                "{} ({}, {}, canonical set {})",
                input,
                self.assembly,
                escape_service_text(release),
                escape_service_text(self.canonical_set.as_deref().unwrap_or("none"))
            )?;
        }
        for note in self.notes() {
            writeln!(out, "{input}\tnote: {}", escape_service_text(&note))?;
        }
        if let Some(names) = &self.names {
            let missing = self
                .genes_without_canonical
                .as_deref()
                .filter(|genes| !genes.is_empty());
            if names.is_empty() {
                let avail = self.names_available.unwrap_or(0);
                let name = sanitize(&self.hgvs_g);
                if avail == 0 {
                    writeln!(out, "{}\t{}\tno overlapping transcripts", input, name)?;
                } else {
                    let noun = if avail == 1 {
                        "transcript"
                    } else {
                        "transcripts"
                    };
                    if let Some(genes) = missing {
                        writeln!(
                            out,
                            "{}\t{}\tno canonical transcript ({avail} overlapping {noun}; genes without canonical: {})",
                            input,
                            name,
                            format_genes_list(genes)
                        )?;
                    } else {
                        writeln!(
                            out,
                            "{}\t{}\t0 transcripts shown ({avail} overlapping {noun})",
                            input, name
                        )?;
                    }
                }
            } else {
                for row in names {
                    write_name_line(input, row, out)?;
                }
                if let Some(genes) = missing {
                    writeln!(
                        out,
                        "{}\tgenes without canonical: {}",
                        input,
                        format_genes_list(genes)
                    )?;
                }
            }
        }
        // Said first, so that nobody takes the classification for that of the other change.
        for said in self.clinvar.iter().flat_map(ClinVar::listed_in_full) {
            writeln!(out, "{input}\t{}", escape_service_text(&said))?;
        }
        match &self.clinvar {
            Some(ClinVar::Records { records, .. }) => {
                for record in records {
                    write_clinvar_record(input, record, out)?;
                }
            }
            Some(found @ ClinVar::Empty { .. }) => {
                if let Some(said) = no_own_record(found) {
                    writeln!(out, "{input}\t{said}")?;
                }
            }
            None => {}
        }
        if let Some(gnomad) = &self.gnomad {
            write_gnomad(input, gnomad, out)?;
        }
        Ok(())
    }
}

/// The line above a text output with anything of ClinVar's, as "no match" is true of one month.
/// It comes once, also for all answers of a prompt, and again only if the service has a new release.
fn clinvar_heading(release: Option<&str>) -> String {
    static SAID: Mutex<Option<String>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(release) = release.filter(|release| said.as_deref() != Some(release)) else {
        return String::new();
    };
    *said = Some(release.to_owned());
    format!("ClinVar {}\n", escape_service_text(&clinvar_month(release)))
}

/// That ClinVar has no record of a change, or where else it has it. The month stands above. None if
/// ClinVar lists a name of the change, because that is said already.
fn no_own_record(clinvar: &ClinVar) -> Option<String> {
    match clinvar.elsewhere_in_full(None) {
        Some(said) => Some(escape_service_text(&said)),
        None if clinvar.listed_by_name().is_empty() => Some("ClinVar no match".to_owned()),
        None => None,
    }
}

fn write_classifications(entries: &[ClinVarClassification], out: &mut dyn Write) -> io::Result<()> {
    write!(out, "\t[")?;
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            write!(out, ", ")?;
        }
        write!(out, "{}: ", escape_service_text(&entry.kind))?;
        match &entry.text {
            Some(text) => write!(out, "{text:?}")?,
            None => write!(out, "null")?,
        }
        if let Some(about) = entry.about() {
            write!(out, ", {}", escape_service_text(&about))?;
        }
        if let Some(review) = &entry.review_status {
            write!(out, " ({review:?})")?;
        }
    }
    write!(out, "]")
}

/// Service texts on one line, or `none` in place of an empty list.
fn joined(texts: &[String], separator: &str, none: &str) -> String {
    if texts.is_empty() {
        return none.to_owned();
    }
    let texts: Vec<_> = texts.iter().map(|text| escape_service_text(text)).collect();
    texts.join(separator)
}

/// The id, the classifications and how many conditions and submissions there are.
fn write_clinvar_summary(record: &ClinVarRecord, out: &mut dyn Write) -> io::Result<()> {
    write!(out, "ClinVar {}", record.variant_id)?;
    if let Some(classes) = &record.classifications {
        write_classifications(classes, out)?;
    }
    if let Some(note) = &record.somatic_only {
        write!(out, "\t{}", escape_service_text(&note.message))?;
    }
    let count = |size: usize| u64::try_from(size).unwrap_or(u64::MAX);
    let submissions = record.submissions.as_ref().map(|list| count(list.len()));
    let sizes = [
        (
            "condition",
            record.conditions.as_ref().map(|list| count(list.len())),
        ),
        (
            "submission",
            submissions.or(record.submission_count.map(u64::from)),
        ),
    ];
    for (word, size) in sizes {
        match size {
            Some(0) => write!(out, "\tno {word}s")?,
            Some(1) => write!(out, "\t1 {word}")?,
            Some(size) => write!(out, "\t{size} {word}s")?,
            None => {}
        }
    }
    Ok(())
}

fn write_clinvar_record(
    input: &str,
    record: &ClinVarRecord,
    out: &mut dyn Write,
) -> io::Result<()> {
    let id = record.variant_id;
    write!(out, "{input}\t")?;
    write_clinvar_summary(record, out)?;
    writeln!(out)?;
    for condition in record.conditions.iter().flatten() {
        writeln!(
            out,
            "{input}\tClinVar {id} condition\t{}\t{}\t{}",
            joined(&condition.names, "; ", "no name given"),
            joined(&condition.kinds, ", ", "no kind given"),
            escape_service_text(&condition.accession)
        )?;
    }
    for submission in record.submissions.iter().flatten() {
        let submitter = submission.submitter.as_deref();
        write!(
            out,
            "{input}\tClinVar {id} submission\t{}",
            submitter.map_or_else(|| "no submitter given".to_owned(), escape_service_text)
        )?;
        write_classifications(&submission.classifications, out)?;
        write!(
            out,
            "\t{}",
            submission.conditions.as_ref().map_or_else(
                || "condition unknown".to_owned(),
                |names| joined(names, "; ", "no condition given")
            )
        )?;
        if !submission.origins.is_empty() {
            write!(out, "\t{} origin", joined(&submission.origins, ", ", ""))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn write_people(count: Option<u64>, word: &str, out: &mut dyn Write) -> io::Result<()> {
    match count {
        Some(1) => write!(out, "\t1 {word}"),
        Some(count) => write!(out, "\t{count} {word}s"),
        None => Ok(()),
    }
}

fn write_gnomad(input: &str, gnomad: &Gnomad, out: &mut dyn Write) -> io::Result<()> {
    write!(out, "{input}\tgnomAD {}", gnomad.status)?;
    if let Some(reason) = &gnomad.reason {
        write!(out, "\t{}", escape_service_text(reason))?;
    }
    match (gnomad.allele_count, gnomad.allele_number) {
        (Some(count), Some(number)) => write!(out, "\t{count} of {number} alleles")?,
        (Some(count), None) => write!(out, "\t{count} alleles have it")?,
        (None, Some(number)) => write!(out, "\t{number} alleles read")?,
        (None, None) => {}
    }
    if let Some(share) = gnomad.frequency {
        write!(out, "\tfrequency {share}")?;
    }
    write_people(gnomad.homozygotes, "homozygote", out)?;
    write_people(gnomad.hemizygotes, "hemizygote", out)?;
    if let Some(warnings) = gnomad.warnings.as_ref().filter(|list| !list.is_empty()) {
        write!(out, "\twarnings {}", joined(warnings, ", ", ""))?;
    }
    writeln!(out)?;
    match &gnomad.highest {
        Some(Some(group)) => write_gnomad_group(input, "highest", group, out)?,
        Some(None) => writeln!(out, "{input}\tgnomAD highest\tnone")?,
        None => {}
    }
    for group in gnomad.groups.iter().flatten() {
        write_gnomad_group(input, "group", group, out)?;
    }
    Ok(())
}

fn write_gnomad_group(
    input: &str,
    what: &str,
    group: &GnomadGroup,
    out: &mut dyn Write,
) -> io::Result<()> {
    write!(
        out,
        "{input}\tgnomAD {what}\t{}\t{} of {} alleles",
        escape_service_text(&group.group),
        group.allele_count,
        group.allele_number
    )?;
    if let Some(share) = group.frequency {
        write!(out, "\tfrequency {share}")?;
    }
    write_people(group.homozygotes, "homozygote", out)?;
    write_people(group.hemizygotes, "hemizygote", out)?;
    writeln!(out)
}

/// Why these fields can't go in a table or a VCF, when one of them is a list or a whole group.
fn needs_json(fields: &[String], instead: &str) -> Option<ErrorEnvelope> {
    const LEAVE_OUT: &str = "leave that field out";
    let refused = |field: &String| {
        let (holds, or) = match field.as_str() {
            "gnomad" => (
                "gnomAD's counts for every group, which have",
                "name single values, such as gnomad.status and gnomad.frequency",
            ),
            "gnomad.groups" => ("gnomAD's counts for every group, which have", LEAVE_OUT),
            "gnomad.highest" => ("gnomAD's counts for a group, which have", LEAVE_OUT),
            "summary" => ("a line for each kind of evidence, which has", LEAVE_OUT),
            name if NAMED_ONLY_FIELDS.contains(&name) => {
                ("a list for each ClinVar record, which has", LEAVE_OUT)
            }
            _ => return None,
        };
        Some(format!(
            "{field} holds {holds} no place in a table or a VCF. Use {instead}, or {or}."
        ))
    };
    let message = fields.iter().find_map(refused)?;
    Some(ErrorEnvelope::new("usage", &message))
}

impl Row for ParseResult {
    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        table::write_tsv_cells(&[&self.hgvs], out)
    }
}

fn input_label(file: Option<&str>, number: usize, input: &str) -> String {
    let file = file
        .map(|file| format!("{}: ", shown_path(Path::new(file))))
        .unwrap_or_default();
    format!("{file}input {number} '{}'", format_input_excerpt(input))
}

fn notes_for<'a>(
    input: &'a str,
    read: Option<&hgvs_sh::ReadAs>,
    more: impl IntoIterator<Item = String>,
) -> Option<(&'a str, Vec<String>)> {
    let notes: Vec<_> = hgvs_sh::ReadAs::notes(read, more).collect();
    (!notes.is_empty()).then_some((input, notes))
}

fn write_notes(file: Option<&str>, number: usize, (input, notes): (&str, Vec<String>)) {
    let label = input_label(file, number, input);
    for note in notes {
        stderr::write_line(&format!("{label}: note: {}", escape_service_text(&note)));
    }
}

impl Row for NormalizeResult {
    fn stderr_notes(&self) -> Option<(&str, Vec<String>)> {
        notes_for(&self.input, self.read_as.as_deref(), [])
    }

    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        table::write_tsv_cells(&[&self.hgvs_g], out)
    }
}

impl Row for ValidationResult {
    fn stderr_notes(&self) -> Option<(&str, Vec<String>)> {
        notes_for(&self.input, self.read_as.as_deref(), [])
    }

    fn negative(&self) -> bool {
        !self.valid
    }

    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        let outcome = match self.reference_ok {
            ReferenceCheck::Checked(true) => "valid",
            ReferenceCheck::Checked(false) => "invalid (reference mismatch)",
            ReferenceCheck::Unchecked if self.syntax_ok && !self.valid => {
                write!(
                    out,
                    "{}\tinvalid (syntax valid, reference unchecked)",
                    sanitize(&self.input)
                )?;
                for issue in &self.issues {
                    if let ValidationIssue::InvalidInput { message, .. } = issue {
                        write!(out, "\t{}", escape_service_text(message))?;
                    }
                }
                return writeln!(out);
            }
            ReferenceCheck::Unchecked if self.syntax_ok => "valid syntax (reference unchecked)",
            ReferenceCheck::Unchecked => "invalid syntax",
        };
        write!(out, "{}\t{outcome}", sanitize(&self.input))?;
        if let Some(build) = &self.matching_assembly {
            let build = sanitize(build);
            write!(out, "\tthe bases fit {build}, perhaps by chance")?;
            if let Some(name) = &self.matching_name {
                write!(out, ": {}", sanitize(name))?;
            }
        }
        writeln!(out)
    }
}

#[derive(Clone)]
struct Output {
    command: &'static str,
    format: OutputFormat,
    /// Suppress completed validation output on stdout and exit 1 on any negative or refusal.
    quiet_validate: bool,
    stderr: Stderr,
    strict: bool,
    annotate_fields: Vec<String>,
    /// Whether the settings choose the genome build, so that a printed command has to name it.
    names_build: bool,
}

impl Output {
    fn new(format: OutputFormat, quiet_validate: bool, quiet: bool, strict: bool) -> Self {
        let structured = matches!(format, OutputFormat::Json | OutputFormat::Tsv);
        Self {
            command: "info",
            format,
            quiet_validate,
            stderr: Stderr::new(structured, quiet),
            strict,
            annotate_fields: Vec::new(),
            names_build: false,
        }
    }

    fn structured_stderr(&self) -> bool {
        self.stderr.is_structured()
    }
}

fn write_single<T: Serialize, R: Row + TsvRow>(
    reply: Result<T, Failure>,
    output: Output,
    row: impl FnOnce(&T) -> &R,
) -> io::Result<ExitCode> {
    let answer = match reply {
        Ok(answer) => answer,
        Err(failure) => {
            return Ok(report(
                output.structured_stderr(),
                exit_code(&failure),
                &failure.body,
            ));
        }
    };
    let result = row(&answer);
    if !output.quiet_validate {
        let mut buf = Vec::new();
        match output.format {
            OutputFormat::Json => {
                serde_json::to_writer(&mut buf, &answer)?;
                buf.push(b'\n');
            }
            OutputFormat::Tsv => {
                R::write_tsv_header(&output.annotate_fields, false, &mut buf)?;
                result.write_tsv_rows(&output.annotate_fields, None, &mut buf)?;
            }
            OutputFormat::Text => {
                if let Some(notes) = result.stderr_notes() {
                    write_notes(None, 1, notes);
                }
                result.glance(&output, &mut buf)?;
                buf.extend(clinvar_heading(result.clinvar_from()).bytes());
                result.text(output.command, &mut buf)?;
            }
        }
        let mut out = terminal::out(output.format);
        out.write_all(&buf)?;
        out.flush()?;
    }
    Ok(ExitCode::from(u8::from(result.negative())))
}

#[derive(Serialize)]
struct BatchSummary<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    failed: Option<usize>,
    #[serde(skip_serializing_if = "is_zero")]
    faults: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_assembly: Option<&'a OtherAssembly>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wrong_bases: Option<&'a WrongBases>,
}

#[derive(Serialize)]
struct InterruptedError<'a> {
    #[serde(flatten)]
    body: &'a ErrorEnvelope,
    first_unfinished: usize,
    failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    faults: usize,
}

fn report_sigint_line(
    structured: bool,
    first_unfinished: usize,
    failed: usize,
    faults: usize,
) -> ExitCode {
    let body = ErrorEnvelope::new(
        "interrupted",
        &format!("Interrupted by Ctrl-C; stopped before input {first_unfinished}"),
    );
    if structured {
        let payload = InterruptedError {
            body: &body,
            first_unfinished,
            failed,
            faults,
        };
        stderr::write_json(&payload);
    } else if failed > 0 {
        stderr::write_line(&format!(
            "interrupted: stopped before input {first_unfinished} ({failed} refused earlier)"
        ));
    } else {
        stderr::write_line(&format!(
            "interrupted: stopped before input {first_unfinished}"
        ));
    }
    ExitCode::from(130)
}

#[derive(Serialize)]
struct JsonItem<'a, T: Serialize> {
    #[serde(flatten)]
    item: &'a BatchItem<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_file: Option<&'a str>,
}

struct BatchWriter {
    output: Output,
    progress: Progress,
    multi_file: bool,
    header_written: bool,
    seen: usize,
    failed: usize,
    faults: usize,
    misfits: Misfits,
    negative: bool,
}

impl BatchWriter {
    fn new(output: Output, total: Option<usize>, multi_file: bool) -> Self {
        let progress = Progress::for_batch(output.stderr.is_quiet(), total);
        Self {
            output,
            progress,
            multi_file,
            header_written: false,
            seen: 0,
            failed: 0,
            faults: 0,
            misfits: Misfits::default(),
            negative: false,
        }
    }

    fn clear_progress(&mut self) {
        self.progress.clear();
    }

    fn write_chunk<T: Serialize + Row + TsvRow>(
        &mut self,
        sources: &mut VecDeque<Option<String>>,
        outcomes: Vec<BatchItem<T>>,
    ) -> io::Result<()> {
        let mut buf = Vec::new();
        // Write one reply at a time. A diagnostic must never overtake a good row.
        let mut out = io::BufWriter::new(terminal::out(self.output.format));
        for item in outcomes {
            let source = sources.pop_front().flatten();
            self.seen += 1;
            self.misfits.see(match &item {
                BatchItem::Ok { .. } => None,
                BatchItem::Error { error, .. } => Some(error),
            });
            match &item {
                BatchItem::Ok { result } => self.negative |= result.negative(),
                BatchItem::Error { error, .. } if error.is_row_fault() => self.faults += 1,
                BatchItem::Error { .. } => self.failed += 1,
            }
            buf.clear();
            self.emit_item(source.as_deref(), item, &mut buf, &mut out)?;
        }
        out.flush()?;
        self.progress.update(self.seen, self.failed);
        Ok(())
    }

    fn emit_item<T: Serialize + Row + TsvRow>(
        &mut self,
        source_file: Option<&str>,
        item: BatchItem<T>,
        buf: &mut Vec<u8>,
        out: &mut impl Write,
    ) -> io::Result<()> {
        if self.output.quiet_validate {
            self.write_refusal(source_file, &item);
            return Ok(());
        }
        match self.output.format {
            OutputFormat::Json => {
                serde_json::to_writer(
                    &mut *buf,
                    &JsonItem {
                        item: &item,
                        source_file,
                    },
                )?;
                buf.push(b'\n');
            }
            OutputFormat::Tsv => {
                if !self.header_written {
                    T::write_tsv_header(&self.output.annotate_fields, self.multi_file, buf)?;
                }
                let tsv_source = self.multi_file.then(|| source_file.unwrap_or(""));
                match item {
                    BatchItem::Ok { result } => {
                        result.write_tsv_rows(&self.output.annotate_fields, tsv_source, buf)?;
                    }
                    BatchItem::Error { input, error, .. } => {
                        let cols = T::tsv_column_count(&self.output.annotate_fields);
                        write_tsv_error_row(&input, tsv_source, cols, &error, buf)?;
                    }
                }
                self.header_written = true;
            }
            OutputFormat::Text => {
                let BatchItem::Ok { result } = item else {
                    out.flush()?;
                    self.write_refusal(source_file, &item);
                    return Ok(());
                };
                if let Some(notes) = result.stderr_notes() {
                    out.flush()?;
                    self.progress.clear();
                    write_notes(source_file, self.seen, notes);
                }
                let file = source_file.map(|file| shown_path(Path::new(file)));
                let add = |raw: &[u8], buf: &mut Vec<u8>| {
                    for line in raw.split_inclusive(|&b| b == b'\n') {
                        if let Some(file) = &file {
                            buf.extend_from_slice(file.as_bytes());
                            buf.push(b':');
                        }
                        buf.extend_from_slice(line);
                    }
                };
                let mut raw = Vec::new();
                result.glance(&self.output, &mut raw)?;
                add(&raw, buf);
                raw.clear();
                result.text(self.output.command, &mut raw)?;
                buf.extend(clinvar_heading(result.clinvar_from()).bytes());
                add(&raw, buf);
            }
        }
        self.progress.clear_before_stdout();
        out.write_all(buf)
    }

    fn report_sigint(&mut self) -> ExitCode {
        self.progress.clear();
        report_sigint_line(
            self.output.structured_stderr(),
            self.seen + 1,
            self.failed,
            self.faults,
        )
    }

    fn report_interruption(&mut self, code: u8, body: &ErrorEnvelope) -> ExitCode {
        self.progress.clear();
        if self.seen == 0 {
            return report(self.output.structured_stderr(), code, body);
        }
        let first_unfinished = self.seen + 1;
        if self.output.structured_stderr() {
            let payload = InterruptedError {
                body,
                first_unfinished,
                failed: self.failed,
                faults: self.faults,
            };
            stderr::write_json(&payload);
        } else {
            stderr::write_line(&format!("{}: {}", body.error.code, problem(&body.error)));
            stderr::write_line(&format!(
                "stopped before input {first_unfinished}: {} refused earlier",
                self.failed
            ));
        }
        ExitCode::from(code)
    }

    fn write_refusal<T: Serialize>(&mut self, source_file: Option<&str>, item: &BatchItem<T>) {
        let BatchItem::Error { input, error, .. } = item else {
            return;
        };
        self.progress.clear();
        if self.output.structured_stderr() {
            stderr::write_json(item);
        } else {
            let label = input_label(source_file, self.seen, input);
            stderr::write_line(&format!("{label}: {}: {}", error.code, problem(error)));
        }
    }

    fn finish(mut self) -> ExitCode {
        self.progress.clear();
        let option = |build: &str| format!("--assembly {build}");
        let other = self.misfits.other_assembly("list", option);
        // Each refused line has said what's wrong with it, so a few that fit nowhere need no more.
        let wrong = (self.misfits.wrong_bases("list"))
            .filter(|wrong| wrong.fit_neither.is_some() || self.misfits.fails());
        if self.output.structured_stderr() {
            let show_counts = self.output.stderr.may_tell_counts() && self.failed + self.faults > 0;
            // A quiet list still says that its bases don't fit the genome build.
            if other.is_some() || wrong.is_some() || show_counts {
                let summary = BatchSummary {
                    failed: show_counts.then_some(self.failed),
                    faults: if show_counts { self.faults } else { 0 },
                    other_assembly: other.as_ref(),
                    wrong_bases: wrong.as_ref(),
                };
                stderr::write_json(&summary);
            }
        } else {
            let lines = other.map(|other| other.line()).into_iter();
            for line in lines.chain(wrong.map(|wrong| wrong.note)) {
                stderr::write_line(&line);
            }
        }
        if self.faults > 0 {
            return ExitCode::from(4);
        }
        let fail = self.misfits.fails()
            || self.output.strict && self.failed > 0
            || self.output.quiet_validate && (self.negative || self.failed > 0);
        ExitCode::from(u8::from(fail))
    }
}

fn run_inputs<S: Serialize + Send + 'static, R: Row + TsvRow + Serialize + Send + 'static>(
    client: &Client,
    plan: InputPlan,
    mut output: Output,
    command_name: &'static str,
    single: impl FnOnce(Client, String) -> Result<S, Failure> + Send + 'static,
    single_row: impl FnOnce(&S) -> &R,
    batch: impl Fn(&Client, &[String]) -> Result<Vec<BatchItem<R>>, Failure> + Send + Sync + 'static,
) -> io::Result<ExitCode> {
    output.command = command_name;
    match plan {
        InputPlan::Single(variant) => {
            let structured = output.structured_stderr();
            let mut progress = Progress::for_single(output.stderr.is_quiet(), client.target());
            match signals::run_interruptible(
                client,
                || progress.tick_waiting(),
                move |c| single(c, variant),
            ) {
                Ok(reply) => {
                    progress.clear();
                    write_single(reply, output, single_row)
                }
                Err(signals::Interrupted) => {
                    progress.clear();
                    Ok(report_sigint_line(structured, 1, 0, 0))
                }
            }
        }
        InputPlan::Batch(mut stream) => {
            let structured = output.structured_stderr();
            let mut writer = BatchWriter::new(output, stream.total(), stream.multi_file());
            let _active = signals::watch(client);
            let mut queue = client.batch_queue(batch);
            let mut sources = VecDeque::new();
            let mut done = false;
            let mut error = None;
            loop {
                while !done && queue.has_capacity() {
                    match stream.next(|| writer.clear_progress()) {
                        Ok(Some(item)) => {
                            sources.push_back(item.source_file);
                            queue.add(item.variant);
                            if stream.may_wait() && queue.check_time() {
                                break;
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            if queue.pause() {
                                break;
                            }
                            if !sources.is_empty() {
                                writer.progress.tick(writer.seen, writer.failed);
                            }
                        }
                        Ok(None) => {
                            done = true;
                            queue.finish();
                        }
                        Err(err) => {
                            error = Some(err);
                            done = true;
                            queue.abandon();
                        }
                    }
                }
                let result = queue.pop(|| writer.progress.tick(writer.seen, writer.failed));
                if signals::is_interrupted() {
                    return Ok(writer.report_sigint());
                }
                let Some(result) = result else { break };
                let items = match result {
                    Ok(items) => items,
                    Err(failure) => {
                        return Ok(writer.report_interruption(exit_code(&failure), &failure.body));
                    }
                };
                writer.write_chunk(&mut sources, items)?;
            }
            if let Some(err) = error {
                return Ok(writer.report_interruption(
                    5,
                    &ErrorEnvelope::new("io_error", &format!("Failed to read input: {err}")),
                ));
            }
            if writer.seen == 0 {
                let message = no_variants_message(command_name, lookup_example(command_name));
                return Ok(report(
                    structured,
                    2,
                    &ErrorEnvelope::new("usage", &message),
                ));
            }
            Ok(writer.finish())
        }
    }
}

struct LookupRun {
    resolved: ResolvedSettings,
    output: Output,
}

fn annotate(
    client: &Client,
    run: LookupRun,
    plan: InputPlan,
    transcripts: Transcripts,
) -> io::Result<ExitCode> {
    let mut output = run.output;
    output.names_build = run.resolved.assembly_origin != SettingOrigin::Default;
    let fields = run.resolved.fields;
    if output.format == OutputFormat::Tsv
        && let Some(refusal) = needs_json(&fields, "--json")
    {
        return Ok(report(output.structured_stderr(), 2, &refusal));
    }
    // The client has the same settings. It leaves the fields to the service if nobody chose any.
    output.annotate_fields = fields;
    let single_transcripts = transcripts.clone();
    run_inputs(
        client,
        plan,
        output,
        "annotate",
        move |worker, variant| {
            worker.annotate(AnnotationRequest::new(variant).transcripts(single_transcripts))
        },
        |answer| &answer.result,
        move |worker, chunk| {
            worker
                .annotate_batch(BatchRequest::new(chunk).transcripts(transcripts.clone()))
                .collect()
        },
    )
}

fn run_lookup(
    client: Client,
    command: Lookup,
    prepared: PreparedInputs,
    run: LookupRun,
) -> io::Result<ExitCode> {
    dispatch(&client, command, prepared.plan, run)
}

fn transcripts(client: &Client, plan: InputPlan, mut output: Output) -> io::Result<ExitCode> {
    output.annotate_fields.push("names".into());
    run_inputs(
        client,
        plan,
        output,
        "transcripts",
        move |worker, variant| worker.transcripts(TranscriptsRequest::new(variant)),
        |answer| &answer.result,
        move |worker, chunk| {
            worker
                .transcripts_batch(TranscriptsBatchRequest::new(chunk))
                .collect()
        },
    )
}

fn validate(
    client: &Client,
    plan: InputPlan,
    check_ref: Option<bool>,
    output: Output,
) -> io::Result<ExitCode> {
    run_inputs(
        client,
        plan,
        output,
        "validate",
        move |worker, variant| {
            let mut req = ValidationRequest::new(variant);
            if let Some(flag) = check_ref {
                req = req.check_ref(flag);
            }
            worker.validate(req)
        },
        |answer| &answer.result,
        move |worker, chunk| {
            let mut req = ValidationBatchRequest::new(chunk);
            if let Some(flag) = check_ref {
                req = req.check_ref(flag);
            }
            worker.validate_batch(req).collect()
        },
    )
}

fn normalize(
    client: &Client,
    plan: InputPlan,
    shift: Shift,
    output: Output,
) -> io::Result<ExitCode> {
    run_inputs(
        client,
        plan,
        output,
        "normalize",
        move |worker, variant| worker.normalize(NormalizeRequest::new(variant).shift(shift)),
        |answer| &answer.result,
        move |worker, chunk| {
            worker
                .normalize_batch(NormalizeBatchRequest::new(chunk).shift(shift))
                .collect()
        },
    )
}

fn dispatch(
    client: &Client,
    command: Lookup,
    plan: InputPlan,
    run: LookupRun,
) -> io::Result<ExitCode> {
    match command {
        Lookup::CToP(protein) => protein.run(plan, client, run.output),
        Lookup::GToC {
            mapping,
            transcript,
        } => mapping.g_to_c(plan, client, run.output, transcript.as_deref()),
        Lookup::CToG { mapping, in_par } => mapping.c_to_g(plan, client, run.output, in_par),
        Lookup::Parse(_) => run_inputs(
            client,
            plan,
            run.output,
            "parse",
            move |worker, variant| worker.parse(variant),
            |answer| &answer.result,
            move |worker, chunk| worker.parse_batch(chunk).collect(),
        ),
        Lookup::Validate {
            check_ref,
            no_check_ref,
            ..
        } => validate(
            client,
            plan,
            no_check_ref.then_some(false).or(check_ref.then_some(true)),
            run.output,
        ),
        Lookup::Normalize { shift, .. } => normalize(client, plan, shift, run.output),
        Lookup::Transcripts { .. } => transcripts(client, plan, run.output),
        Lookup::Search { .. } => search::run(client, plan, run.output),
        Lookup::Annotate { transcripts, .. } => annotate(client, run, plan, transcripts),
    }
}

fn grammar() -> clap::Command {
    Cli::command()
        .bin_name("hgvs")
        .after_help(offline::root_after_help())
        .help_template(offline::HELP)
        .mut_subcommands(|command| {
            command
                .help_template(offline::HELP)
                .mut_subcommands(|sub| sub.help_template(offline::HELP))
        })
}

fn args_want_structured_stderr() -> bool {
    let mut args = env::args_os().peekable();
    while let Some(arg) = args.next() {
        if arg == "--json" || arg == "--tsv" || arg == "--format=json" || arg == "--format=tsv" {
            return true;
        }
        if arg == "--format"
            && let Some(next) = args.peek()
            && (*next == "json" || *next == "tsv")
        {
            return true;
        }
    }
    false
}

fn early_structured_stderr(flag_format: Option<OutputFormat>) -> bool {
    match flag_format {
        Some(fmt) => matches!(fmt, OutputFormat::Json | OutputFormat::Tsv),
        None => matches!(env::var("HGVS_FORMAT").as_deref(), Ok("json" | "tsv")),
    }
}

/// Resolve settings for the command and shell, always applying CLI format precedence
/// (typed flag or session, `HGVS_FORMAT`, profile, config file, default).
fn resolve_settings(
    layers: &[(&ClientOptions, SettingOrigin)],
    format_layers: &[(Option<OutputFormat>, SettingOrigin)],
) -> Result<ResolvedSettings, SettingFailure> {
    let fallback = [(None, SettingOrigin::Flag)];
    let format_layers = if format_layers.is_empty() {
        &fallback[..]
    } else {
        format_layers
    };
    ClientOptions::resolve_with_layers_and_format_origin(layers, format_layers)
}

/// Resolve the output format from an explicit flag or `HGVS_FORMAT`, rejecting invalid values.
fn resolve_flag_or_env_format(
    flag_format: Option<OutputFormat>,
) -> Result<OutputFormat, Box<ErrorEnvelope>> {
    if let Some(format) = flag_format {
        return Ok(format);
    }
    match env::var_os("HGVS_FORMAT") {
        None => Ok(OutputFormat::Text),
        Some(raw) => match raw.into_string() {
            Ok(text) => text.parse().map_err(|_| {
                Box::new(ErrorEnvelope::new(
                    "invalid_config",
                    "HGVS_FORMAT must be text, json or tsv.",
                ))
            }),
            Err(_) => Err(Box::new(ErrorEnvelope::new(
                "invalid_config",
                "HGVS_FORMAT must be valid UTF-8.",
            ))),
        },
    }
}

fn run_info(cli_options: Options, flag_format: Option<OutputFormat>) -> ExitCode {
    let early = early_structured_stderr(flag_format);
    let quiet = cli_options.quiet;
    let options = ClientOptions {
        allow_insecure_http: cli_options.allows_insecure_http(),
        url: cli_options.url,
        config: cli_options.config,
        profile: cli_options.profile,
        parallel: cli_options.parallel,
        max_retries: cli_options.max_retries,
        timeout_ms: cli_options.timeout,
        ..Default::default()
    };
    let resolved = match resolve_settings(
        &[(&options, SettingOrigin::Flag)],
        &[(flag_format, SettingOrigin::Flag)],
    ) {
        Ok(resolved) => resolved,
        Err(err) => return report(early, setting_exit_code(&err), &err.failure.body),
    };
    let structured = matches!(resolved.format, OutputFormat::Json | OutputFormat::Tsv);
    let client = match connect(&resolved) {
        Ok(client) => client,
        Err(failure) => return report(structured, exit_code(&failure), &failure.body),
    };
    let output = Output::new(resolved.format, false, quiet, false);
    let mut progress = Progress::for_single(quiet, client.target());
    match signals::run_interruptible(&client, || progress.tick_waiting(), |worker| worker.info()) {
        Ok(reply) => {
            progress.clear();
            output_status(structured, write_single(reply, output, |answer| answer))
        }
        Err(signals::Interrupted) => {
            progress.clear();
            report_sigint_line(structured, 1, 0, 0)
        }
    }
}

fn run_cli_lookup(
    cli_options: Options,
    flag_format: Option<OutputFormat>,
    mut lookup: Lookup,
) -> ExitCode {
    let early = early_structured_stderr(flag_format);
    let command_name = lookup.name();
    let example = lookup.example();
    let prepared = match lookup.take_inputs().prepare(&PrepareContext {
        stdin_is_terminal: io::stdin().is_terminal(),
        quiet: cli_options.quiet,
        command_name,
        example,
    }) {
        Ok(prepared) => prepared,
        Err(message) => return report(early, 2, &ErrorEnvelope::new("usage", &message)),
    };
    let options = lookup.client_options(&cli_options, prepared.batch_size);
    let resolved = match resolve_settings(
        &[(&options, SettingOrigin::Flag)],
        &[(flag_format, SettingOrigin::Flag)],
    ) {
        Ok(resolved) => resolved,
        Err(err) => return report(early, setting_exit_code(&err), &err.failure.body),
    };
    let structured = matches!(resolved.format, OutputFormat::Json | OutputFormat::Tsv);
    let client = match connect(&resolved) {
        Ok(client) => client,
        Err(failure) => return report(structured, exit_code(&failure), &failure.body),
    };
    let quiet = cli_options.quiet && matches!(lookup, Lookup::Validate { .. });
    let run = LookupRun {
        output: Output::new(
            resolved.format,
            quiet,
            cli_options.quiet,
            prepared.fail_on_item_error,
        ),
        resolved,
    };
    output_status(structured, run_lookup(client, lookup, prepared, run))
}

/// Only after a refusal, let clap distinguish the two paths from option values.
fn pedigree_hint(err: &clap::Error) -> Option<String> {
    use clap::error::{ContextKind, ContextValue};
    let ContextValue::String(extra) = err.get(ContextKind::InvalidArg)? else {
        return None;
    };
    if extra.starts_with('-') && extra != "-" {
        return None;
    }
    let matches = grammar().ignore_errors(true).try_get_matches().ok()?;
    let (name, args) = matches.subcommand()?;
    let key = match name {
        "view" => "path",
        "vcf" => "input",
        _ => return None,
    };
    let first = args.get_one::<PathBuf>(key)?.as_path();
    let second = Path::new(extra);
    let pedigree = |p: &Path| {
        p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ped"))
    };
    let (file, ped) = match (pedigree(first), pedigree(second)) {
        (true, false) => (second, first),
        (false, true) => (first, second),
        _ => return None,
    };
    Some(format!(
        "Give the pedigree with --ped: hgvs {name} {} --ped {}",
        shown_path(file),
        shown_path(ped)
    ))
}

fn emit_clap_exit(err: &clap::Error) -> ExitCode {
    let text = terminal::parser(err);
    if err.use_stderr() {
        if args_want_structured_stderr() {
            return report(
                true,
                2,
                &ErrorEnvelope::new("usage", "Invalid arguments. See hgvs --help."),
            );
        }
        if err.kind() == clap::error::ErrorKind::UnknownArgument
            && let Some(hint) = pedigree_hint(err)
        {
            stderr::write_line(&hint);
            return ExitCode::from(2);
        }
        let code = u8::try_from(err.exit_code()).unwrap_or(2);
        stderr::write_bytes(text.as_bytes());
        return ExitCode::from(code);
    }
    let result = {
        let mut stream = terminal::out(OutputFormat::Text);
        stream
            .write_all(text.as_bytes())
            .and_then(|()| stream.flush())
            .map(|()| ExitCode::SUCCESS)
    };
    output_status(args_want_structured_stderr(), result)
}

fn main() -> ExitCode {
    log::set_max_level(log::LevelFilter::Off);
    // Let clap locate the command after global options. Never interpret a flag
    // value or the input of an existing command as a request to annotate.
    let mut matches = match grammar().try_get_matches().or_else(|error| {
        if error.kind() == clap::error::ErrorKind::InvalidSubcommand
            && let Ok(top) = grammar().allow_external_subcommands(true).try_get_matches()
            && top
                .subcommand_name()
                .and_then(hgvs_sh::table::address)
                .is_some()
        {
            let mut args: Vec<_> = env::args_os().collect();
            args.insert(1, "annotate".into());
            return grammar().try_get_matches_from(args);
        }
        Err(error)
    }) {
        Ok(matches) => matches,
        Err(err) => return emit_clap_exit(&err),
    };
    let input_indices = matches.subcommand().and_then(|(name, sub)| {
        matches!(
            name,
            "parse"
                | "validate"
                | "normalize"
                | "c-to-p"
                | "g-to-c"
                | "c-to-g"
                | "transcripts"
                | "search"
                | "annotate"
        )
        .then(|| input::extract_indices(sub))
    });
    let mut cli = match Cli::from_arg_matches_mut(&mut matches) {
        Ok(cli) => cli,
        Err(err) => return emit_clap_exit(&err),
    };
    if let (Command::Lookup(lookup), Some(indices)) = (&mut cli.command, input_indices) {
        lookup.set_input_indices(indices);
    }
    let cli_options = cli.options;
    let flag_format = match cli_options.requested_format() {
        Ok(format) => format,
        Err(message) => {
            return report(
                args_want_structured_stderr(),
                2,
                &ErrorEnvelope::new("usage", message),
            );
        }
    };
    let early = early_structured_stderr(flag_format);
    match cli.command {
        Command::Completions { shell } => {
            output_status(early, offline::generate_completions(shell))
        }
        Command::Man { command } => output_status(early, offline::generate_man(&command, early)),
        Command::Config(args) => output_status(early, args.run(cli_options, flag_format)),
        Command::Info => {
            signals::install();
            run_info(cli_options, flag_format)
        }
        Command::Lookup(lookup) => {
            signals::install();
            run_cli_lookup(cli_options, flag_format, lookup)
        }
        Command::Gene(args) => {
            signals::install();
            args.run(cli_options, flag_format)
        }
        Command::Vcf(args) => {
            signals::install();
            output_status(early, args.run(cli_options, flag_format))
        }
        Command::Table(args) => {
            signals::install();
            output_status(early, args.run(cli_options, flag_format))
        }
        Command::View(args) => {
            // A second Ctrl-C must not end it before the terminal is given back.
            signals::enter_shell_mode();
            signals::install();
            output_status(early, args.run(&cli_options, early))
        }
        Command::FilterFields => output_status(early, filter::print_fields(flag_format)),
        Command::Shell(args) => {
            if !args.force_interactive && !io::stdin().is_terminal() {
                return report(
                    early,
                    2,
                    &ErrorEnvelope::new(
                        "usage",
                        "hgvs shell requires a terminal on standard input. Pipe variants to `hgvs annotate -` instead, or pass --force-interactive.",
                    ),
                );
            }
            signals::enter_shell_mode();
            signals::install();
            output_status(early, args.run(cli_options, flag_format))
        }
    }
}

fn output_status(json: bool, result: io::Result<ExitCode>) -> ExitCode {
    match result {
        Ok(code) => code,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            let detail = error.to_string().replace(['\r', '\n'], " ");
            report(
                json,
                5,
                &ErrorEnvelope::new("io_error", &format!("Failed to write output: {detail}")),
            )
        }
    }
}
