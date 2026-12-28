//! One writer for a terminal and a pipe. A failed diagnostic never changes the exit code.

use hgvs_sh::{
    ErrorEnvelope, OutputFormat,
    cells::{is_harmful, problem, sanitize},
};
use serde::Serialize;
use std::{
    io::{self, BufWriter, IsTerminal, Write},
    process::ExitCode,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Line,
    Rows,
    Json,
}

struct Writer<W>(W, Style);

impl<W: Write> Write for Writer<W> {
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes)?;
        Ok(bytes.len())
    }

    #[inline]
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let (out, style) = (&mut self.0, self.1);
        // The JSON encoder already escapes C0.
        if style == Style::Json && bytes.is_ascii() && !bytes.contains(&127) {
            return out.write_all(bytes);
        }
        for chunk in bytes.utf8_chunks() {
            let text = chunk.valid();
            let mut start = 0;
            for (at, ch) in text.char_indices() {
                if !is_harmful(ch) || (style != Style::Line && matches!(ch, '\t' | '\n')) {
                    continue;
                }
                out.write_all(text.split_at(at).0.split_at(start).1.as_bytes())?;
                if style == Style::Json {
                    for unit in ch.encode_utf16(&mut [0; 2]) {
                        write!(out, "\\u{unit:04x}")?;
                    }
                } else {
                    out.write_all(b" ")?;
                }
                start = at + ch.len_utf8();
            }
            out.write_all(text.split_at(start).1.as_bytes())?;
            for byte in chunk.invalid() {
                out.write_all(&[if (128..=159).contains(byte) {
                    b' '
                } else {
                    *byte
                }])?;
            }
        }
        Ok(())
    }
}

fn stdout() -> io::StdoutLock<'static> {
    #[expect(
        clippy::disallowed_methods,
        reason = "Open standard output for the terminal writer"
    )]
    let stream = io::stdout();
    stream.lock()
}

fn stderr() -> io::StderrLock<'static> {
    #[expect(
        clippy::disallowed_methods,
        reason = "Open standard error for the terminal writer"
    )]
    let stream = io::stderr();
    stream.lock()
}

pub(super) fn out(format: OutputFormat) -> impl Write {
    Writer(
        stdout(),
        if format == OutputFormat::Json {
            Style::Json
        } else {
            Style::Rows
        },
    )
}

/// Even on stdout, VCF rows are file bytes. Only the other two formats are display output.
pub(super) fn vcf(format: super::vcf::OutFormat) -> BufWriter<Box<dyn Write>> {
    use super::vcf::OutFormat;
    let stream: Box<dyn Write> = match format {
        OutFormat::Vcf | OutFormat::Xlsx => Box::new(stdout()),
        OutFormat::Tsv => Box::new(out(OutputFormat::Tsv)),
        OutFormat::Ndjson => Box::new(out(OutputFormat::Json)),
    };
    BufWriter::with_capacity(64 * 1024, stream)
}

/// The sheet has separated its cell text from its row breaks. Preserve its initial mark.
pub(super) fn sheet(bytes: &[u8]) -> io::Result<()> {
    let mut stream = BufWriter::new(stdout());
    let mark = b"\xef\xbb\xbf";
    let mut body = bytes;
    if let Some(rest) = bytes.strip_prefix(mark) {
        stream.write_all(mark)?;
        body = rest;
    }
    let mut rows = Writer(stream, Style::Rows);
    for (index, line) in body.split(|b| *b == b'\r').enumerate() {
        if index > 0 && !line.starts_with(b"\n") {
            rows.write_all(b"\n")?;
        }
        rows.write_all(line)?;
    }
    rows.flush()
}

pub(super) fn stdout_is_terminal() -> bool {
    stdout().is_terminal()
}

pub(super) fn is_terminal() -> bool {
    stderr().is_terminal()
}

pub(super) fn write_bytes(bytes: &[u8]) {
    let _ = Writer(stderr(), Style::Rows).write_all(bytes);
}

pub(super) fn write_line(line: &str) {
    let mut err = stderr();
    let _ = Writer(&mut err, Style::Line)
        .write_all(line.as_bytes())
        .and_then(|()| writeln!(err));
}

pub(super) fn progress(line: &str, clear: bool) {
    let mut err = stderr();
    let _ = err.write_all(b"\r");
    let _ = Writer(&mut err, Style::Line).write_all(line.as_bytes());
    if clear {
        let _ = err.write_all(b"\r");
    }
}

/// Replace layout within a rejected argument before the parser's own lines are displayed.
pub(super) fn parser(err: &clap::Error) -> String {
    use clap::error::ContextValue;
    let mut text = err.to_string();
    for (_, value) in err.context() {
        let args = match value {
            ContextValue::String(arg) => std::slice::from_ref(arg),
            ContextValue::Strings(args) => args.as_slice(),
            _ => continue,
        };
        for arg in args.iter().filter(|arg| arg.contains(['\t', '\n'])) {
            // A suggestion can repeat the value after the end-of-options marker.
            for prefix in ["", "-- "] {
                text = text.replace(
                    &format!("'{prefix}{arg}'"),
                    &format!("'{prefix}{}'", sanitize(arg)),
                );
            }
        }
    }
    text
}

pub(super) fn write_json<T: Serialize>(value: &T) {
    if let Ok(mut buf) = serde_json::to_vec(value) {
        buf.push(b'\n');
        let _ = Writer(stderr(), Style::Json).write_all(&buf);
    }
}

/// Write an error diagnostic to stderr. A failed write changes nothing.
pub(super) fn diagnostic(structured: bool, body: &ErrorEnvelope) {
    if structured {
        write_json(body);
    } else {
        write_line(&format!("{}: {}", body.error.code, problem(&body.error)));
    }
}

/// Write an error diagnostic to stderr and return `code` unchanged.
pub(super) fn report(structured: bool, code: u8, body: &ErrorEnvelope) -> ExitCode {
    diagnostic(structured, body);
    ExitCode::from(code)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Stderr {
    structured: bool,
    quiet: bool,
}

impl Stderr {
    pub(super) const fn new(structured: bool, quiet: bool) -> Self {
        Self { structured, quiet }
    }

    pub(super) const fn is_structured(self) -> bool {
        self.structured
    }

    pub(super) const fn is_quiet(self) -> bool {
        self.quiet
    }

    /// Progress and counts are silenced by `-q`; errors and warnings are not.
    pub(super) const fn may_tell_counts(self) -> bool {
        !self.quiet
    }
}
