//! Read variant inputs from arguments, standard input and files.

use super::{signals, stderr};
use clap::Args;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    num::NonZeroUsize,
    path::{Path, PathBuf},
};

pub(super) const BYTE_ORDER_MARK: &str = "\u{feff}";
const MAX_COUNTABLE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const KEYBOARD_NOTICE: &str =
    "Reading variants from the keyboard, one per line. Press Ctrl-D to finish.";

pub(super) use hgvs_sh::excerpt as format_input_excerpt;
use hgvs_sh::shown_path;

pub(super) fn no_variants_message(command_name: &str, example: &str) -> String {
    format!(
        "No variants given; for example: {example} (or use -f FILE or pipe to stdin). Try 'hgvs {command_name} --help'."
    )
}

#[derive(Default)]
pub(super) struct InputIndices {
    variants: Vec<usize>,
    files: Vec<usize>,
}

pub(super) fn extract_indices(matches: &clap::ArgMatches) -> InputIndices {
    let variants = if matches.ids().any(|id| id == "variants") {
        matches
            .indices_of("variants")
            .map(Iterator::collect)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let files = if matches.ids().any(|id| id == "files") {
        matches
            .indices_of("files")
            .map(Iterator::collect)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    InputIndices { variants, files }
}

#[derive(Args, Default)]
pub(super) struct Inputs {
    /// Variants to look up, or '-' for standard input. Quote metacharacters such as '>'.
    variants: Vec<String>,
    /// Read FILE or '-' for standard input. Each nonblank line goes to the service, also from a pipe. Give one variant per line, no patient names or numbers. Repeat or use a glob.
    #[arg(short = 'f', long = "file", value_name = "FILE")]
    files: Vec<PathBuf>,
    /// Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job).
    #[arg(long)]
    pub(super) batch_size: Option<NonZeroUsize>,
    /// Exit 1 after emitting every item if any input was refused.
    #[arg(long)]
    pub(super) fail_on_item_error: bool,
    #[arg(skip)]
    indices: InputIndices,
}

pub(super) struct PreparedInputs {
    pub(super) plan: InputPlan,
    pub(super) batch_size: Option<NonZeroUsize>,
    pub(super) fail_on_item_error: bool,
}

pub(super) struct VariantItem {
    pub(super) variant: String,
    pub(super) source_file: Option<String>,
}

pub(super) enum InputPlan {
    Single(String),
    Batch(VariantStream),
}

pub(super) struct PrepareContext<'a> {
    pub(super) stdin_is_terminal: bool,
    pub(super) quiet: bool,
    pub(super) command_name: &'a str,
    pub(super) example: &'a str,
}

enum FileSpec {
    Stdin,
    File(PathBuf),
}

impl Inputs {
    pub(super) fn set_indices(&mut self, indices: InputIndices) {
        self.indices = indices;
    }

    pub(super) fn contains_stdin_dash(&self) -> bool {
        self.variants.iter().any(|arg| arg.as_str() == "-")
            || self
                .files
                .iter()
                .any(|path| path.as_path() == Path::new("-"))
    }

    pub(super) fn prepare(self, ctx: &PrepareContext<'_>) -> Result<PreparedInputs, String> {
        let stdin_count = self
            .variants
            .iter()
            .filter(|arg| arg.as_str() == "-")
            .count()
            + self
                .files
                .iter()
                .filter(|path| path.as_path() == Path::new("-"))
                .count();
        if stdin_count > 1 {
            return Err("Standard input '-' may be given only once. Remove the extra '-'.".into());
        }
        let batch_size = self.batch_size;
        let fail_on_item_error = self.fail_on_item_error;
        let has_file_flag = !self.files.is_empty();
        if self.variants.is_empty() && !has_file_flag {
            if ctx.stdin_is_terminal {
                return Err(no_variants_message(ctx.command_name, ctx.example));
            }
            return Ok(PreparedInputs {
                plan: InputPlan::Batch(VariantStream::new([Source::Stdin], false, false)),
                batch_size,
                fail_on_item_error,
            });
        }
        for (idx, arg) in self.variants.iter().enumerate() {
            let pos = idx + 1;
            if arg.trim().is_empty() {
                return Err(format!(
                    "Variant argument {pos} is empty, usually from an unset shell variable. Pass a non-empty variant description or check the variable."
                ));
            }
            if !has_file_flag && arg != "-" && is_file_argument(Path::new(arg)) {
                // Uncut, so the suggested command still works for a long path.
                let shown = shown_path(Path::new(arg));
                return Err(format!("'{shown}' is a file. Use -f {shown}."));
            }
        }
        if !has_file_flag && self.variants.len() == 1 && stdin_count == 0 {
            let Some(variant) = self.variants.into_iter().next() else {
                return Err(no_variants_message(ctx.command_name, ctx.example));
            };
            return Ok(PreparedInputs {
                plan: InputPlan::Single(variant),
                batch_size,
                fail_on_item_error,
            });
        }
        let stream = build_batch_stream(
            self.variants,
            self.files,
            self.indices,
            has_file_flag,
            ctx.stdin_is_terminal && !ctx.quiet,
        )?;
        Ok(PreparedInputs {
            plan: InputPlan::Batch(stream),
            batch_size,
            fail_on_item_error,
        })
    }
}

fn build_batch_stream(
    variants: Vec<String>,
    files: Vec<PathBuf>,
    indices: InputIndices,
    has_file_flag: bool,
    notify_keyboard: bool,
) -> Result<VariantStream, String> {
    let variants_len = variants.len();
    let mut plain_variants = Vec::new();
    let mut file_specs: Vec<(usize, FileSpec)> = Vec::new();
    for (idx, arg) in variants.into_iter().enumerate() {
        let order = indices.variants.get(idx).copied().unwrap_or(idx);
        if arg == "-" {
            file_specs.push((order, FileSpec::Stdin));
        } else if has_file_flag && is_file_argument(Path::new(&arg)) {
            file_specs.push((order, FileSpec::File(PathBuf::from(arg))));
        } else {
            plain_variants.push(arg);
        }
    }
    for (idx, path) in files.into_iter().enumerate() {
        let order = indices
            .files
            .get(idx)
            .copied()
            .unwrap_or(variants_len + idx);
        if path.as_path() == Path::new("-") {
            file_specs.push((order, FileSpec::Stdin));
        } else {
            file_specs.push((order, FileSpec::File(path)));
        }
    }
    file_specs.sort_by_key(|(order, _)| *order);
    let multi_file = file_specs.len() > 1;
    let mut sources = VecDeque::with_capacity(plain_variants.len() + file_specs.len());
    let mut total = Some(plain_variants.len());
    sources.extend(plain_variants.into_iter().map(Source::Arg));
    for (_, spec) in file_specs {
        match spec {
            FileSpec::Stdin => {
                total = None;
                sources.push_back(Source::Stdin);
            }
            FileSpec::File(path) => {
                let mut file = open_input_file(&path)?;
                if let Some(count) = total {
                    total = count_file_variants(&mut file).map(|n| count.saturating_add(n));
                }
                let label = path.display().to_string();
                sources.push_back(Source::File(label, file));
            }
        }
    }
    Ok(VariantStream::from_queue(
        sources,
        total,
        multi_file,
        notify_keyboard,
    ))
}

fn count_file_variants(file: &mut File) -> Option<usize> {
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_COUNTABLE_FILE_BYTES {
        return None;
    }
    let mut reader = BufReader::new(&*file);
    let mut count = 0usize;
    let mut line = Vec::new();
    for number in 0.. {
        line.clear();
        let read = reader.read_until(b'\n', &mut line).ok()?;
        if read == 0 {
            break;
        }
        let mark = if number == 0 { BYTE_ORDER_MARK } else { "" };
        let line = line.strip_prefix(mark.as_bytes()).unwrap_or(&line);
        if line.iter().any(|b| !b.is_ascii_whitespace()) {
            count = count.saturating_add(1);
        }
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    Some(count)
}

pub(super) fn output_conflict(input: &Path, output: Option<&Path>) -> Option<String> {
    let to = output?;
    #[cfg(windows)]
    if let Err(error) = hgvs_sh::disk_path(input).and_then(|()| hgvs_sh::disk_path(to)) {
        return Some(error.to_string());
    }
    if to.is_dir() {
        return Some(format!(
            "Cannot write output to '{}': path is a directory.",
            shown_path(to)
        ));
    }
    if input == Path::new("-") {
        return None;
    }
    #[cfg(windows)]
    let same = match hgvs_sh::same_file(input, to) {
        Ok(same) => same,
        Err(error) => return Some(error.to_string()),
    };
    #[cfg(not(windows))]
    let same = input == to || same_file::is_same_file(input, to).unwrap_or(false);
    same.then(|| {
        format!(
            "Output path '{}' (-o) must not overwrite the input file. Choose a different path.",
            shown_path(to)
        )
    })
}

fn is_file_argument(path: &Path) -> bool {
    #[cfg(windows)]
    if hgvs_sh::disk_path(path).is_err() {
        return false;
    }
    path.is_file()
}

fn open_input_file(path: &Path) -> Result<File, String> {
    #[cfg(windows)]
    {
        hgvs_sh::disk_path(path).map_err(|e| e.to_string())?;
        if path.is_dir() {
            return Err(format!(
                "Cannot read input file '{}': path is a directory. Pass a file of one variant per line.",
                shown_path(path)
            ));
        }
    }
    let file = File::open(path).map_err(|err| {
        format!(
            "Cannot read input file '{}': {err}. Check the path and permissions.",
            shown_path(path)
        )
    })?;
    if file.metadata().is_ok_and(|meta| meta.is_dir()) {
        return Err(format!(
            "Cannot read input file '{}': path is a directory. Pass a file of one variant per line.",
            shown_path(path)
        ));
    }
    Ok(file)
}

enum Source {
    Arg(String),
    Stdin,
    File(String, File),
}

enum Active {
    Stdin {
        reader: BufReader<Box<dyn Read>>,
        label: Option<String>,
    },
    File {
        reader: BufReader<File>,
        label: Option<String>,
        on_disk: bool,
    },
}

impl Active {
    fn read_line(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        match self {
            Self::Stdin { reader, .. } => reader.read_until(b'\n', buf),
            Self::File { reader, .. } => reader.read_until(b'\n', buf),
        }
    }

    fn label(&self) -> Option<String> {
        match self {
            Self::Stdin { label, .. } | Self::File { label, .. } => label.clone(),
        }
    }
}

pub(super) struct VariantStream {
    sources: VecDeque<Source>,
    active: Option<Active>,
    line: Vec<u8>,
    /// The next line is the first of its source, where Windows programs put a byte-order mark.
    at_start: bool,
    total: Option<usize>,
    multi_file: bool,
    notify_keyboard: bool,
}

impl VariantStream {
    fn new(
        sources: impl IntoIterator<Item = Source>,
        multi_file: bool,
        notify_keyboard: bool,
    ) -> Self {
        Self::from_queue(
            sources.into_iter().collect(),
            None,
            multi_file,
            notify_keyboard,
        )
    }

    fn from_queue(
        sources: VecDeque<Source>,
        total: Option<usize>,
        multi_file: bool,
        notify_keyboard: bool,
    ) -> Self {
        Self {
            sources,
            active: None,
            line: Vec::new(),
            at_start: true,
            total,
            multi_file,
            notify_keyboard,
        }
    }

    pub(super) fn total(&self) -> Option<usize> {
        self.total
    }

    pub(super) fn multi_file(&self) -> bool {
        self.multi_file
    }

    /// Whether the next read may wait for whoever writes the input. A file on disk never does,
    /// and neither does a line that has already been read.
    pub(super) fn may_wait(&self) -> bool {
        match &self.active {
            Some(Active::Stdin { reader, .. }) => !reader.buffer().contains(&b'\n'),
            Some(Active::File {
                reader, on_disk, ..
            }) => !on_disk && !reader.buffer().contains(&b'\n'),
            None => false,
        }
    }

    /// The next variant, or none at the end. `WouldBlock` means that a pipe has nothing right now.
    pub(super) fn next(
        &mut self,
        mut on_keyboard: impl FnMut(),
    ) -> io::Result<Option<VariantItem>> {
        loop {
            if let Some(active) = self.active.as_mut() {
                active.read_line(&mut self.line)?;
                if self.line.is_empty() {
                    self.active = None;
                    self.at_start = true;
                    continue;
                }
                let line = String::from_utf8(std::mem::take(&mut self.line)).map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "stream did not contain valid UTF-8",
                    )
                })?;
                let mark = if std::mem::take(&mut self.at_start) {
                    BYTE_ORDER_MARK
                } else {
                    ""
                };
                let line = line.strip_prefix(mark).unwrap_or(&line);
                if line.trim().is_empty() {
                    continue;
                }
                return Ok(Some(VariantItem {
                    // People join the answers to their own table by this, so it stays as it is.
                    variant: line.trim_end_matches(['\r', '\n']).to_owned(),
                    source_file: active.label(),
                }));
            }
            match self.sources.pop_front() {
                Some(Source::Arg(variant)) => {
                    return Ok(Some(VariantItem {
                        variant,
                        source_file: None,
                    }));
                }
                Some(Source::Stdin) => {
                    if self.notify_keyboard {
                        self.notify_keyboard = false;
                        on_keyboard();
                        stderr::write_line(KEYBOARD_NOTICE);
                    }
                    self.active = Some(Active::Stdin {
                        reader: BufReader::new(Box::new(signals::interruptible_stdin())),
                        label: self.multi_file.then(|| "-".to_owned()),
                    });
                }
                Some(Source::File(label, file)) => {
                    let on_disk = file.metadata().is_ok_and(|meta| meta.is_file());
                    self.active = Some(Active::File {
                        reader: BufReader::new(file),
                        label: self.multi_file.then_some(label),
                        on_disk,
                    });
                }
                None => return Ok(None),
            }
        }
    }

    /// Lines from a reader that a test controls, in place of standard input.
    #[cfg(test)]
    pub(super) fn from_reader(reader: Box<dyn Read>) -> Self {
        let mut stream = Self::new([], false, false);
        stream.active = Some(Active::Stdin {
            reader: BufReader::new(reader),
            label: None,
        });
        stream
    }
}

#[cfg(test)]
#[test]
fn terminal_without_variants_is_a_usage_error() {
    let message = Inputs::default()
        .prepare(&PrepareContext {
            stdin_is_terminal: true,
            quiet: false,
            command_name: "parse",
            example: "hgvs parse 'NM_004333.6:c.1799T>A'",
        })
        .err()
        .expect("terminal with no variants must fail");
    assert!(
        message.contains("No variants given") && message.contains("Try 'hgvs parse --help'"),
        "unexpected terminal usage message: {message}"
    );
}
