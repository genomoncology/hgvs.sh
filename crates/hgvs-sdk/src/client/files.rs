//! Shared native file work. A token owns only the connections of its own calls.
use super::{Client, ClientOptions, Failure};
use crate::filter::Filter;
use crate::vcf::{Column, session::Fault};
use std::{
    fmt, io,
    path::Path,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

impl Client {
    /// Resolve the same environment, profile and configuration file as the command.
    pub fn from_env() -> Result<Self, Failure> {
        ClientOptions::default().resolve_with_env()?.build_client()
    }

    /// A filter that distinguishes reasons for a missing ClinVar record needs this answer.
    pub(super) fn clinvar_names(&self, filter: &Filter<Column>) -> bool {
        filter.asks_why() && self.info().is_ok_and(|info| info.has_combinations())
    }
}

/// Clone the token before starting work. Calling [cancel](Self::cancel) stops every
/// file operation and active request attached to the token.
#[derive(Clone, Debug, Default)]
pub struct Cancel {
    stopped: Arc<AtomicBool>,
    active: Arc<Mutex<Vec<Weak<Client>>>>,
}

impl Cancel {
    /// A fresh, independent token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Interrupt current work. The token stays cancelled.
    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        let mut clients = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for client in clients.drain(..).filter_map(|c| c.upgrade()) {
            client.cancel();
        }
    }

    pub(super) fn client(&self, client: &Client) -> Arc<Client> {
        let client = Arc::new(client.clone().with_cancel(self.stopped.clone()));
        let mut clients = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        clients.retain(|c| c.strong_count() > 0);
        clients.push(Arc::downgrade(&client));
        client
    }

    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub(super) fn check(&self) -> Result<(), VcfError> {
        if self.stopped() {
            Err(VcfError::cancelled())
        } else {
            Ok(())
        }
    }
}

/// A file operation failed. A stream reports how far it got, even on a network error.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct VcfError {
    #[serde(skip)]
    lookup: Option<Failure>,
    code: String,
    message: String,
    first_unfinished: Option<usize>,
}

impl VcfError {
    /// Machine-readable failure code.
    pub fn code(&self) -> &str {
        &self.code
    }
    /// First data row not completed, starting at one, when known.
    pub fn first_unfinished(&self) -> Option<usize> {
        self.first_unfinished
    }

    #[doc(hidden)]
    pub fn lookup_failure(&self) -> Option<&Failure> {
        self.lookup.as_ref()
    }
    pub(super) fn lookup(error: Failure) -> Self {
        let mut result = Self::new("connection_error", error.to_string());
        result.lookup = Some(error);
        result
    }
    pub(super) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            lookup: None,
            code: code.into(),
            message: message.into(),
            first_unfinished: None,
        }
    }
    pub(super) fn explain(mut self, reason: &str) -> Self {
        self.message.push(' ');
        self.message.push_str(reason);
        self
    }
    pub(super) fn before(mut self, row: usize) -> Self {
        self.first_unfinished = Some(row);
        self
    }
    pub(super) fn cancelled() -> Self {
        Self::new("cancelled", "VCF operation cancelled.")
    }
    pub(super) fn offline() -> Self {
        Self::new("usage", "This needs a lookup. Lookups are disabled.")
    }
}

impl From<io::Error> for VcfError {
    fn from(err: io::Error) -> Self {
        Self::new("io_error", err.to_string())
    }
}
impl From<Fault> for VcfError {
    fn from(err: Fault) -> Self {
        Self::new(&err.code, err.message)
    }
}
impl fmt::Display for VcfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(n) = self.first_unfinished {
            write!(f, "Before row {n}: ")?;
        }
        f.write_str(&self.message)
    }
}
impl std::error::Error for VcfError {}

/// Refuse device namespaces, pipe shares and alternate streams before opening a path.
#[cfg(windows)]
pub fn disk_path(path: &Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    for component in path.components() {
        let invalid = match component {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => false,
                Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => {
                    let share = share.to_string_lossy();
                    let share = share.trim_end_matches([' ', '.']);
                    host.is_empty()
                        || host == "."
                        || host == "?"
                        || host.to_string_lossy().contains(':')
                        || share.is_empty()
                        || share.contains(':')
                        || share.eq_ignore_ascii_case("pipe")
                }
                Prefix::DeviceNS(_) | Prefix::Verbatim(_) => true,
            },
            Component::Normal(part) => {
                let part = part.to_string_lossy();
                let name = part
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .trim_end()
                    .to_ascii_uppercase();
                part.contains(':')
                    || matches!(
                        name.as_str(),
                        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                    )
                    || name
                        .strip_prefix("COM")
                        .or_else(|| name.strip_prefix("LPT"))
                        .is_some_and(|n| {
                            matches!(
                                n,
                                "1" | "2"
                                    | "3"
                                    | "4"
                                    | "5"
                                    | "6"
                                    | "7"
                                    | "8"
                                    | "9"
                                    | "¹"
                                    | "²"
                                    | "³"
                            )
                        })
            }
            _ => false,
        };
        if invalid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose a Windows file name without a device name, named pipe or alternate data stream.",
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn identity(file: &std::fs::File) -> Option<(u64, u64)> {
    let info = winapi_util::file::information(file).ok()?;
    let key = (info.volume_serial_number(), info.file_index());
    (key.0 != 0 && key.1 != 0).then_some(key)
}

/// Compare validated paths while both handles are open, including through an SMB share.
#[cfg(windows)]
pub fn same_file(input: &Path, output: &Path) -> io::Result<bool> {
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    if input == output {
        return Ok(true);
    }
    let uncertain =
        || io::Error::other("The output may overwrite the input. Choose a new file name.");
    // Request only metadata, even when another application has the destination open.
    let open = |path: &Path| OpenOptions::new().access_mode(0).open(path);
    let destination = match open(output) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(uncertain()),
    };
    let source = match open(input) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound || input.is_dir() => return Ok(false),
        Err(_) => return Err(uncertain()),
    };
    if let (Some(a), Some(b)) = (identity(&source), identity(&destination)) {
        if a == b {
            return Ok(true);
        }
        if a.0 == b.0 {
            return Ok(false);
        }
    }
    // A server may omit the ID or report a different volume from the local drive.
    let stamp = |file: &File| {
        file.metadata()
            .and_then(|meta| Stamp::of(&meta))
            .map_err(|_| uncertain())
    };
    if stamp(&source)? == stamp(&destination)? {
        return Err(uncertain());
    }
    Ok(false)
}

pub(super) fn check_path(input: Option<&Path>, output: &Path) -> Result<(), VcfError> {
    #[cfg(windows)]
    disk_path(output)?;
    let Some(input) = input else { return Ok(()) };
    #[cfg(windows)]
    let same = same_file(input, output)?;
    #[cfg(not(windows))]
    let same = input == output || output.canonicalize().is_ok_and(|p| p == input);
    if same {
        return Err(VcfError::new(
            "usage",
            "The output must not overwrite the input VCF.",
        ));
    }
    Ok(())
}

/// Why this place is no good for a new file from an open one. The code is `exists` if only a yes is
/// missing.
pub(super) fn check_place(source: &Path, path: &Path, replaces: bool) -> Result<(), VcfError> {
    check_path(Some(source), path).map_err(|error| match error.code() {
        "usage" => VcfError::new(
            "usage",
            "That is the file that is open, and it stays as it is.",
        ),
        _ => error,
    })?;
    if path.is_dir() {
        let name = name_of(path);
        return Err(VcfError::new("usage", format!("{name} is a folder.")));
    }
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty());
    if let Some(folder) = folder.filter(|folder| !folder.is_dir()) {
        let text = format!("There is no folder {}.", crate::shown_path(folder));
        return Err(VcfError::new("usage", text));
    }
    if !replaces && path.symlink_metadata().is_ok() {
        return Err(exists(path));
    }
    Ok(())
}

/// Let the finished file appear.
pub(super) fn publish(
    out: super::atomic::OutputSink<'_>,
    path: &Path,
    replaces: bool,
) -> Result<(), VcfError> {
    if replaces {
        return Ok(out.commit()?);
    }
    // Somebody else may have taken the name meanwhile.
    out.commit_new().map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => exists(path),
        io::ErrorKind::Unsupported => VcfError::new(
            "exists",
            "On this disk a file that gets the same name just now would be lost.",
        ),
        _ => error.into(),
    })
}

/// It names the folder too, because the name that somebody wrote can lead anywhere.
fn exists(path: &Path) -> VcfError {
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    let folder = folder.map_or_else(String::new, |folder| {
        format!(", in {}", crate::shown_path(&folder))
    });
    VcfError::new(
        "exists",
        format!("{} is there already{folder}.", name_of(path)),
    )
}

pub(super) fn name_of(path: &Path) -> String {
    crate::shown_path(path.file_name().map_or(path, Path::new))
}

pub(super) fn read_ped(path: &Path) -> Result<String, String> {
    #[cfg(windows)]
    disk_path(path).map_err(|e| e.to_string())?;
    std::fs::read_to_string(path).map_err(|error| {
        format!(
            "Cannot read PED file '{}': {error}. Check the path and permissions.",
            crate::shown_path(path)
        )
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub(super) size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(windows)]
    identity: Option<(u64, u64)>,
    #[cfg(not(unix))]
    created: std::time::SystemTime,
}

impl Stamp {
    // Take the ID from the handle that supplied the bytes, never from a second
    // lookup of a name that may already have been replaced.
    pub(super) fn opened(file: &std::fs::File) -> io::Result<Self> {
        let stamp = Self::of(&file.metadata()?)?;
        #[cfg(windows)]
        let stamp = Self {
            identity: identity(file),
            ..stamp
        };
        Ok(stamp)
    }

    pub(super) fn at(path: &Path) -> io::Result<Self> {
        #[cfg(windows)]
        return Self::opened(&std::fs::File::open(path)?);
        #[cfg(not(windows))]
        Self::of(&path.metadata()?)
    }

    #[cfg(all(feature = "excel", not(windows)))]
    pub(super) fn same_file(&self, other: &Self) -> bool {
        #[cfg(unix)]
        {
            self.identity == other.identity
        }
        #[cfg(not(unix))]
        {
            self == other
        }
    }

    pub(super) fn of(meta: &std::fs::Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            size: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
            #[cfg(windows)]
            identity: None,
            #[cfg(not(unix))]
            created: meta.created()?,
        })
    }
}

pub(super) fn read_all(mut input: impl io::Read, cancel: &Cancel) -> Result<Vec<u8>, VcfError> {
    let mut bytes = Vec::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        cancel.check()?;
        match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(buf.get(..n).unwrap_or_default()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(_) if cancel.stopped() => return Err(VcfError::cancelled()),
            Err(e) => return Err(e.into()),
        }
    }
    cancel.check()?;
    Ok(bytes)
}
