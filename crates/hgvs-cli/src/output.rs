//! Where the rows of a VCF go: standard output, or a file that appears only when it is whole.

use super::{sort::Sorter, table::write_tsv_cells, zipped::BlockGzip};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

pub(super) const NOTHING_SORTED: &str = "Nothing was written, because --sort writes at the end.";
pub(super) const NO_FILE: &str = "No file was written.";

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

enum FileWriter {
    Plain(BufWriter<File>),
    Zipped(Box<BlockGzip<File>>),
}

impl FileWriter {
    /// The name says which one, as it does for the tools that read the file.
    fn new(file: File, path: &Path) -> Self {
        let ends_in = |wanted: &str| {
            let extension = path.extension();
            extension.is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
        };
        if ends_in("gz") || ends_in("bgz") {
            Self::Zipped(Box::new(BlockGzip::new(file)))
        } else {
            Self::Plain(BufWriter::with_capacity(64 * 1024, file))
        }
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Plain(out) => out.write_all(bytes),
            Self::Zipped(out) => out.write_all(bytes),
        }
    }

    fn finish(self) -> io::Result<()> {
        match self {
            Self::Plain(mut out) => out.flush(),
            Self::Zipped(out) => out.finish().map(drop),
        }
    }
}

pub(super) struct AtomicFile {
    temp_path: PathBuf,
    final_path: PathBuf,
    writer: Option<FileWriter>,
    committed: bool,
}

impl AtomicFile {
    fn create(final_path: &Path) -> io::Result<Self> {
        let parent = final_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let pid = std::process::id();
        for _ in 0..128 {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let temp_path = parent.join(format!(".hgvs-vcf-{pid}-{id}.tmp"));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
            {
                Ok(file) => {
                    return Ok(Self {
                        temp_path,
                        final_path: final_path.to_path_buf(),
                        writer: Some(FileWriter::new(file, final_path)),
                        committed: false,
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Could not allocate a unique temporary output file",
        ))
    }

    fn writer(&mut self) -> io::Result<&mut FileWriter> {
        self.writer
            .as_mut()
            .ok_or_else(|| io::Error::other("output writer already closed"))
    }

    fn commit(mut self) -> io::Result<()> {
        if let Some(writer) = self.writer.take() {
            writer.finish()?;
        }
        fs::rename(&self.temp_path, &self.final_path)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for AtomicFile {
    fn drop(&mut self) {
        if !self.committed {
            self.writer = None;
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

pub(super) enum OutputSink<'a> {
    Stdout(BufWriter<Box<dyn Write + 'a>>),
    File(AtomicFile),
    /// Holds every line until the end, for the output behind it.
    Sorted(Box<Sorter>, Box<Self>),
}

impl OutputSink<'_> {
    pub(super) fn write_cells(&mut self, cells: &[String]) -> io::Result<()> {
        let cells: Vec<_> = cells.iter().map(String::as_str).collect();
        let mut line = Vec::new();
        write_tsv_cells(&cells, &mut line)?;
        self.write_all(&line)
    }

    pub(super) fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Stdout(out) => out.write_all(bytes),
            Self::File(file) => file.writer()?.write_all(bytes),
            Self::Sorted(sorter, _) => {
                sorter.write(bytes);
                Ok(())
            }
        }
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Stdout(out) => out.flush(),
            // Nobody reads a file before it is whole.
            Self::File(_) | Self::Sorted(..) => Ok(()),
        }
    }

    pub(super) fn is_stdout(&self) -> bool {
        matches!(self, Self::Stdout(_))
    }

    /// What to add to the message of a run that stops early.
    pub(super) fn left_behind(&self) -> Option<&'static str> {
        match self {
            Self::Stdout(_) => None,
            Self::File(_) => Some(NO_FILE),
            Self::Sorted(..) => Some(NOTHING_SORTED),
        }
    }

    pub(super) fn commit(self) -> io::Result<()> {
        match self {
            Self::Stdout(mut out) => out.flush(),
            Self::File(file) => file.commit(),
            Self::Sorted(_, out) => out.commit(),
        }
    }
}

pub(super) fn file(path: &Path) -> io::Result<OutputSink<'static>> {
    AtomicFile::create(path).map(OutputSink::File)
}
