//! File readers for language bindings. A reader stays on its opening worker.
//! Only owned arguments and answers cross the channel.
use crate::{Cancel, Client, TableError, Transcripts, Vcf, VcfError, VcfStream, vcf::FrameColumn};
use std::{
    path::PathBuf,
    process,
    sync::{
        Mutex, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, ThreadId},
};

#[derive(Debug)]
pub struct Error(pub String, pub String, pub Option<usize>);
pub type Result<T> = std::result::Result<T, Error>;

impl From<VcfError> for Error {
    fn from(e: VcfError) -> Self {
        Self(e.code().into(), e.to_string(), e.first_unfinished())
    }
}
impl From<TableError> for Error {
    fn from(e: TableError) -> Self {
        Self(e.code().into(), e.to_string(), None)
    }
}
type Task<T> = Box<dyn FnOnce(T) -> T + Send>;
#[derive(Debug)]
pub struct Worker<T> {
    owner: (u32, ThreadId),
    cancel: Mutex<Cancel>,
    renew: fn(T, Cancel) -> T,
    tasks: Sender<Task<T>>,
}

fn owner() -> (u32, ThreadId) {
    (process::id(), thread::current().id())
}

fn stopped() -> Error {
    Error(
        "connection_error".into(),
        "The file worker stopped. Reopen the file.".into(),
        None,
    )
}

impl<T: 'static> Worker<T> {
    pub fn open(
        renew: fn(T, Cancel) -> T,
        open: impl FnOnce(Cancel) -> Result<T> + Send + 'static,
    ) -> std::io::Result<(Self, Receiver<Result<()>>)> {
        let (tasks, queue) = mpsc::channel::<Task<T>>();
        let (ready, rx) = mpsc::channel();
        let cancel = Cancel::new();
        let token = cancel.clone();
        thread::Builder::new().spawn(move || {
            let mut file = match open(token) {
                Ok(file) => file,
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            if ready.send(Ok(())).is_ok() {
                for task in queue {
                    file = task(file);
                }
            }
        })?;
        let worker = Self {
            owner: owner(),
            cancel: Mutex::new(cancel),
            renew,
            tasks,
        };
        Ok((worker, rx))
    }

    pub fn is_owner(&self) -> bool {
        owner() == self.owner
    }

    // Queue a fresh token behind the interrupted operation, even if it takes
    // longer to stop than the host can wait.
    pub fn interrupt(&self) {
        let mut cancel = self.cancel.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *cancel).cancel();
        let token = cancel.clone();
        let renew = self.renew;
        let _ = self.tasks.send(Box::new(move |file| renew(file, token)));
    }
    pub fn call<R: Send + 'static>(
        &self,
        task: impl FnOnce(&mut T) -> Result<R> + Send + 'static,
    ) -> Result<Receiver<Result<R>>> {
        if !self.is_owner() {
            return Err(stopped());
        }
        let (tx, rx) = mpsc::channel();
        self.tasks
            .send(Box::new(move |mut file| {
                let _ = tx.send(task(&mut file));
                file
            }))
            .map_err(|_| stopped())?;
        Ok(rx)
    }
}

#[derive(Debug)]
pub struct Index<R = std::collections::HashMap<String, Option<String>>> {
    pub roles: R,
    pub ped: Option<PathBuf>,
    pub sample: Option<String>,
    pub assembly: Option<String>,
    pub transcripts: Transcripts,
}

impl<R: serde::Serialize> Index<R> {
    pub fn open(self, path: PathBuf, client: Option<Client>, cancel: Cancel) -> Result<Vcf> {
        let Self {
            roles,
            ped,
            sample,
            assembly,
            transcripts,
        } = self;
        let mut file = Vcf::open_with_cancel(path, cancel)?
            .roles(parse(encode(roles)?)?)
            .transcripts(transcripts);
        if let Some(name) = sample {
            file = file.sample(&name);
        }
        if let Some(build) = assembly {
            file = file.assembly(&build)?;
        }
        if let Some(path) = ped {
            file = file.ped(path)?;
        }
        if let Some(client) = client {
            file = file.with_client(&client);
        }
        Ok(file)
    }
}

pub fn frame(
    file: &Vcf,
    filter: Option<String>,
    columns: Option<Vec<String>>,
    order: Option<String>,
) -> Result<Vec<FrameColumn>> {
    let mut rows = file.rows();
    if let Some(filter) = filter {
        rows = rows.filter(&filter);
    }
    if let Some(columns) = columns {
        rows = rows.columns(columns);
    }
    if let Some(order) = order {
        rows = rows.order(&order);
    }
    Ok(rows.frame()?)
}

pub fn parse<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    serde_json::from_value(value).map_err(|e| Error("usage".into(), e.to_string(), None))
}

pub fn encode(data: impl serde::Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(data).map_err(|e| Error("invalid_response".into(), e.to_string(), None))
}

pub struct Stream {
    source: Option<VcfStream>,
    rows: Option<<VcfStream as IntoIterator>::IntoIter>,
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream").finish_non_exhaustive()
    }
}

impl Stream {
    pub fn open(
        path: PathBuf,
        client: Option<Client>,
        filter: Option<String>,
        assembly: Option<String>,
        cancel: Cancel,
    ) -> Result<Self> {
        let mut source = if path == std::path::Path::new("-") {
            VcfStream::read_with_cancel(std::io::stdin(), cancel)?
        } else {
            VcfStream::open_with_cancel(path, cancel)?
        };
        if let Some(line) = filter {
            source = source.filter(&line);
        }
        if let Some(build) = assembly {
            source = source.assembly(&build);
        }
        if let Some(client) = client {
            source = source.with_client(&client);
        }
        Ok(Self {
            source: Some(source),
            rows: None,
        })
    }
    pub fn read_row(&mut self) -> Result<Option<crate::VcfRow>> {
        if let Some(source) = self.source.take() {
            self.rows = Some(source.into_iter());
        }
        Ok(self.rows.as_mut().and_then(Iterator::next).transpose()?)
    }
    pub fn save(&mut self, path: PathBuf) -> Result<serde_json::Value> {
        let file = self.source.take().ok_or_else(|| {
            Error(
                "usage".into(),
                "Save a stream before iterating over it.".into(),
                None,
            )
        })?;
        encode(file.save(path)?)
    }
}

pub fn open_table(
    path: PathBuf,
    sheet: Option<String>,
    assembly: Option<String>,
    on: Option<String>,
    columns: crate::table::Choice,
    cancel: Cancel,
) -> Result<crate::Table> {
    let wish = crate::table::Wish {
        columns,
        assembly,
        on,
        ..Default::default()
    };
    Ok(crate::TableOptions {
        sheet,
        wish,
        cancel,
        ..Default::default()
    }
    .open(path)?)
}

pub fn plan(file: &mut crate::Table, client: Option<&Client>) -> Result<serde_json::Value> {
    encode(plan_parts(file, client)?)
}

/// Leave the names separate for bindings that deliver them a page at a time.
pub fn plan_parts<'a>(
    file: &'a mut crate::Table,
    client: Option<&Client>,
) -> Result<crate::table::Plan<'a>> {
    Ok(match client {
        Some(client) => file.plan_for(client)?,
        None => file.plan()?,
    })
}

pub fn page(file: &mut crate::Table, from: usize) -> Result<serde_json::Value> {
    encode(
        file.page(&crate::table::Which {
            from,
            count: Some(2048),
            ..Default::default()
        })?
        .rows,
    )
}

pub fn diagram(
    file: &Vcf,
    kind: String,
    within: Option<String>,
    who: Option<String>,
) -> Result<serde_json::Value> {
    encode(file.diagram(
        parse(kind.into())?,
        within.as_deref(),
        who.map(|who| parse(who.into())).transpose()?,
    )?)
}

/// A finalizer can run without access to the cursor, even after interruption.
#[derive(Clone, Debug, Default)]
pub struct Edits(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Edits {
    pub fn unsaved(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn update(
        &self,
        file: &mut Vcf,
        change: impl FnOnce(&mut Vcf) -> std::result::Result<(), VcfError>,
    ) -> Result<()> {
        change(file)?;
        self.0.store(
            file.note_counts().unsaved,
            std::sync::atomic::Ordering::Release,
        );
        Ok(())
    }
}
