//! Where the rows of a VCF go: a writer, or a file that appears only when it is whole.

use super::{bgzf::BlockGzip, sort::Sorter, tsv::write_tsv_cells};
use crate::{core::xlsx::Book, vcf::Table};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);
/// The temporary files that are there now.
static UNFINISHED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// End the program at once, and leave no file that isn't whole. Other threads stop where they are and
/// drop nothing.
pub fn exit_without_files(code: i32) -> ! {
    // Nobody can start another one while this holds the list.
    let mut unfinished = UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner);
    for path in std::mem::take(&mut *unfinished) {
        let _ = fs::remove_file(path);
    }
    std::process::exit(code)
}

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

    fn finish(self) -> io::Result<File> {
        match self {
            Self::Plain(out) => out.into_inner().map_err(|err| err.into_error()),
            Self::Zipped(out) => out.finish(),
        }
    }
}

/// A temporary file beside its final path, removed on drop unless committed.
pub struct AtomicFile {
    temp_path: PathBuf,
    final_path: PathBuf,
    writer: Option<FileWriter>,
    committed: bool,
}

impl AtomicFile {
    pub(super) fn spool() -> io::Result<Self> {
        Self::create(&std::env::temp_dir().join("rows"), true)
    }

    pub(super) fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer()?.write_all(bytes)
    }

    pub(super) fn read_back(&mut self) -> io::Result<File> {
        let mut file = self
            .writer
            .take()
            .ok_or_else(|| io::Error::other("Already read"))?
            .finish()?;
        file.rewind()?;
        Ok(file)
    }

    fn create(final_path: &Path, for_stream: bool) -> io::Result<Self> {
        #[cfg(windows)]
        super::disk_path(final_path)?;
        let parent = final_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let pid = std::process::id();
        for _ in 0..128 {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let temp_path = parent.join(format!(".hgvs-vcf-{pid}-{id}.tmp"));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true).read(for_stream);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            // On the list from its first moment, whoever ends the program.
            let mut unfinished = UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner);
            match options.open(&temp_path) {
                Ok(file) => {
                    // Only the descriptor keeps a stdout spool alive. A kill closes it.
                    let anonymous = cfg!(unix) && for_stream;
                    if anonymous {
                        fs::remove_file(&temp_path)?;
                    } else {
                        unfinished.insert(temp_path.clone());
                    }
                    return Ok(Self {
                        temp_path,
                        final_path: final_path.to_path_buf(),
                        writer: Some(FileWriter::new(file, final_path)),
                        committed: anonymous,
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

    #[cfg(unix)]
    fn publication_mode(&self) -> io::Result<fs::Permissions> {
        use std::os::unix::fs::PermissionsExt;
        let metadata = match fs::metadata(&self.final_path) {
            Ok(existing) => existing,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                // Let the directory and umask set the usual mode on an empty file.
                // Changing the process umask to read it would race other threads.
                let name = self.temp_path.with_extension("mode");
                let empty = File::create_new(&name)?;
                fs::remove_file(name)?;
                empty.metadata()?
            }
            Err(err) => return Err(err),
        };
        Ok(fs::Permissions::from_mode(
            metadata.permissions().mode() & 0o777,
        ))
    }

    /// Write what is left, so that the file only has to appear.
    fn finish(&mut self) -> io::Result<()> {
        if let Some(writer) = self.writer.take() {
            let file = writer.finish()?;
            #[cfg(unix)]
            file.set_permissions(self.publication_mode()?)?;
            drop(file);
        }
        Ok(())
    }

    /// The finished file takes a name that nothing has. The kind is `AlreadyExists` if something has
    /// it by now, and `Unsupported` if this disk can't tell. What the name has is never touched.
    fn commit_new(mut self) -> io::Result<()> {
        self.finish()?;
        // A link is refused where a rename would replace. The temporary name goes with the drop.
        fs::hard_link(&self.temp_path, &self.final_path).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => error,
            _ => io::Error::new(io::ErrorKind::Unsupported, error),
        })
    }

    fn commit(mut self) -> io::Result<()> {
        self.finish()?;
        #[cfg(windows)]
        if self
            .final_path
            .metadata()
            .is_ok_and(|m| m.permissions().readonly())
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "The destination is read-only. Choose another file. The original is unchanged.",
            ));
        }
        fs::rename(&self.temp_path, &self.final_path).map_err(|err| {
            if cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32 | 33)) {
                return io::Error::new(err.kind(),
                    "Cannot replace the file. Close it if it is open or choose a writable destination. The original is unchanged.");
            }
            err
        })?;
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
        let mut unfinished = UNFINISHED.lock().unwrap_or_else(PoisonError::into_inner);
        unfinished.remove(&self.temp_path);
    }
}

/// Sequential or sorted output for a run.
pub enum OutputSink<'a> {
    /// Buffered stream supplied by the caller.
    Writer(BufWriter<Box<dyn Write + 'a>>),
    /// A file that becomes visible on commit.
    File(AtomicFile),
    /// A stream that must receive nothing until the entire workbook is ready.
    Staged(AtomicFile, BufWriter<Box<dyn Write + 'a>>),
    /// Holds every line until the end, for the output behind it.
    Sorted(Box<Sorter>, Box<Self>),
}

/// Where completed rows go if the run stops.
#[derive(Debug, PartialEq, Eq)]
pub enum Destination {
    /// The caller retains completed rows.
    Writer,
    /// The destination remains unchanged.
    File,
    /// Rows still await sorting.
    Sorted,
}

impl std::fmt::Debug for OutputSink<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.destination().fmt(f)
    }
}

impl std::fmt::Debug for AtomicFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AtomicFile")
            .field("committed", &self.committed)
            .finish_non_exhaustive()
    }
}

impl OutputSink<'_> {
    pub(super) fn stage(self) -> io::Result<Self> {
        let Self::Writer(out) = self else {
            return Ok(self);
        };
        let file = AtomicFile::create(&std::env::temp_dir().join("workbook.xlsx"), true)?;
        Ok(Self::Staged(file, out))
    }

    pub(super) fn write_cells(
        &mut self,
        cells: &[String],
        book: &mut Option<Book>,
        table: &Table,
    ) -> io::Result<()> {
        let cells: Vec<_> = cells.iter().map(String::as_str).collect();
        let mut line = Vec::new();
        write_tsv_cells(&cells, &mut line)?;
        self.write_line(&line, book, Some(table))
    }

    /// The sorter receives plain records. Pack them only once their final order is known.
    pub(super) fn write_line(
        &mut self,
        line: &[u8],
        book: &mut Option<Book>,
        table: Option<&Table>,
    ) -> io::Result<()> {
        if let (Some(book), Some(table)) = (book, table)
            && !matches!(self, Self::Sorted(..))
        {
            book.write(
                std::str::from_utf8(line).map_err(io::Error::other)?,
                &table.numeric,
            )?;
            let ready = book.ready();
            if !ready.is_empty() {
                self.write_all(ready)?;
                ready.clear();
            }
            return Ok(());
        }
        self.write_all(line)
    }

    /// Append bytes to this output.
    pub fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Writer(out) => out.write_all(bytes),
            Self::File(file) | Self::Staged(file, _) => file.writer()?.write_all(bytes),
            Self::Sorted(sorter, _) => {
                sorter.write(bytes);
                Ok(())
            }
        }
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Writer(out) => out.flush(),
            // Nobody reads a file before it is whole.
            Self::File(_) | Self::Staged(..) | Self::Sorted(..) => Ok(()),
        }
    }

    pub(super) fn is_writer(&self) -> bool {
        matches!(self, Self::Writer(_))
    }

    pub(super) fn destination(&self) -> Destination {
        match self {
            Self::Writer(_) => Destination::Writer,
            Self::File(_) | Self::Staged(..) => Destination::File,
            Self::Sorted(..) => Destination::Sorted,
        }
    }

    /// Take a name that nothing has, or fail.
    pub(super) fn commit_new(self) -> io::Result<()> {
        match self {
            Self::File(file) => file.commit_new(),
            other => other.commit(),
        }
    }

    /// Finish the stream and publish a completed file.
    pub fn commit(self) -> io::Result<()> {
        match self {
            Self::Writer(mut out) => out.flush(),
            Self::File(file) => file.commit(),
            Self::Staged(mut file, mut out) => {
                let FileWriter::Plain(buffer) = file.writer()? else {
                    return Err(io::Error::other("Expected an uncompressed temporary file"));
                };
                buffer.flush()?;
                let input = buffer.get_mut();
                input.rewind()?;
                io::copy(input, &mut out)?;
                out.flush()
            }
            Self::Sorted(_, out) => out.commit(),
        }
    }
}

/// Create a file output, block compressed for gz and bgz extensions.
pub fn file(path: &Path) -> io::Result<OutputSink<'static>> {
    AtomicFile::create(path, false).map(OutputSink::File)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody else takes the name while the file is written. That one stays, also when the new one
    /// fails, and nothing but a finished file ever has the name.
    #[test]
    fn a_new_file_never_touches_one_that_came_meanwhile() -> io::Result<()> {
        let folder = std::env::temp_dir().join(format!("hgvs-new-file-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        let path = folder.join("a.tsv");
        let write = || -> io::Result<OutputSink<'static>> {
            let mut out = file(&path)?;
            out.write_all(b"ours")?;
            Ok(out)
        };
        let ours = write()?;
        assert!(!path.exists());
        fs::write(&path, "theirs")?;
        let refused = ours.commit_new().map_err(|error| error.kind());
        assert_eq!(refused, Err(io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&path)?, b"theirs");
        write()?.commit()?;
        assert_eq!(fs::read(&path)?, b"ours");
        fs::remove_file(&path)?;
        write()?.commit_new()?;
        assert_eq!(fs::read(&path)?, b"ours");
        // No temporary file is left.
        assert_eq!(fs::read_dir(&folder)?.count(), 1);
        fs::remove_dir_all(&folder)
    }
}
