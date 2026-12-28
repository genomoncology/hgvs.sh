//! Keep each non-Send reader on one worker for its lifetime. Only owned replies cross.
use hgvs_sh::{
    Cancel, Client, Table, Vcf,
    file_worker::{self, Edits, Index, Result, Stream, encode, frame},
    table::Choice,
    vcf::Values,
};
use pyo3::{
    exceptions::PyRuntimeError,
    prelude::*,
    types::{PyDict, PyList},
};
use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

struct Worker<T>(file_worker::Worker<T>);

fn stopped() -> PyErr {
    PyRuntimeError::new_err("The file worker stopped. Reopen the file.")
}

impl<T: 'static> Worker<T> {
    fn open(
        py: Python<'_>,
        renew: fn(T, Cancel) -> T,
        open: impl FnOnce(Cancel) -> Result<T> + Send + 'static,
    ) -> PyResult<Self> {
        let (handle, rx) = file_worker::Worker::open(renew, open)?;
        let worker = Self(handle);
        worker.wait(py, rx)?;
        Ok(worker)
    }

    fn check_owner(&self) -> PyResult<()> {
        if !self.0.is_owner() {
            return Err(PyRuntimeError::new_err(
                "Open a separate file in this thread. For a new process use spawn or forkserver.",
            ));
        }
        Ok(())
    }

    fn call<R: Send + 'static>(
        &self,
        py: Python<'_>,
        task: impl FnOnce(&mut T) -> Result<R> + Send + 'static,
    ) -> PyResult<R> {
        self.check_owner()?;
        let rx = self.0.call(task).map_err(|_| stopped())?;
        self.wait(py, rx)
    }

    fn object<'py, R: serde::Serialize>(
        &self,
        py: Python<'py>,
        task: impl FnOnce(&mut T) -> Result<R> + Send + 'static,
    ) -> PyResult<Bound<'py, PyAny>> {
        let value = self.call(py, move |file| encode(task(file)?))?;
        crate::convert::json_value_to_py(py, value)
    }

    fn wait<R: Send>(&self, py: Python<'_>, mut rx: Receiver<Result<R>>) -> PyResult<R> {
        loop {
            let (channel, reply) = py.detach(move || {
                let reply = rx.recv_timeout(Duration::from_millis(5));
                (rx, reply)
            });
            rx = channel;
            if let Err(e) = py.check_signals() {
                // Let the writer drop its staging file before Python inspects the directory.
                if matches!(reply, Err(RecvTimeoutError::Timeout)) {
                    self.0.interrupt();
                    py.detach(move || {
                        let _ = rx.recv_timeout(Duration::from_millis(10));
                    });
                }
                return Err(e);
            }
            match reply {
                Ok(result) => {
                    return result.map_err(|e| crate::errors::raw_error(py, &e.0, &e.1, e.2));
                }
                Err(RecvTimeoutError::Timeout) => (),
                Err(RecvTimeoutError::Disconnected) => return Err(stopped()),
            }
        }
    }
}

#[pyclass]
pub(crate) struct NativeVcf(Worker<Vcf>, Edits);

#[pymethods]
impl NativeVcf {
    fn check_owner(&self) -> PyResult<()> {
        self.0.check_owner()
    }

    #[new]
    #[expect(clippy::too_many_arguments, reason = "Each option comes from open_vcf")]
    #[pyo3(signature=(path,client,roles,ped,sample,assembly,transcripts))]
    fn new(
        py: Python<'_>,
        path: PathBuf,
        client: Option<&crate::NativeClient>,
        roles: std::collections::HashMap<String, Option<String>>,
        ped: Option<PathBuf>,
        sample: Option<String>,
        assembly: Option<String>,
        transcripts: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let transcripts = crate::NativeClient::parse_transcripts(py, transcripts)?;
        let client = client.map(|c| c.client.clone());
        Worker::open(py, Vcf::with_cancel, move |cancel| {
            Index {
                roles,
                ped,
                sample,
                assembly,
                transcripts,
            }
            .open(path, client, cancel)
        })
        .map(|worker| Self(worker, Edits::default()))
    }

    // A finalizer can run on a different thread. It never consults the file cursor.
    fn unsaved(&self) -> usize {
        self.1.unsaved()
    }

    fn choices<'py>(&self, py: Python<'py>, field: String) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, move |v| Ok(v.choices(&field)?))
    }
    #[pyo3(signature=(kind,within,who))]
    fn diagram<'py>(
        &self,
        py: Python<'py>,
        kind: String,
        within: Option<String>,
        who: Option<String>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let reply = self
            .0
            .call(py, move |v| file_worker::diagram(v, kind, within, who))?;
        crate::convert::json_value_to_py(py, reply)
    }
    fn progress<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |v| Ok(v.progress()))
    }
    fn unreadable<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |v| Ok(v.unreadable()))
    }
    fn notes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |v| Ok(v.notes()))
    }
    fn note_counts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |v| Ok(v.note_counts()))
    }
    fn set_note(&self, py: Python<'_>, row: usize, alt: String, note: String) -> PyResult<()> {
        let pending = self.1.clone();
        self.0.call(py, move |v| {
            pending.update(v, |v| v.set_note(row, &alt, &note))
        })
    }
    fn save(&self, py: Python<'_>, path: PathBuf) -> PyResult<()> {
        let pending = self.1.clone();
        self.0
            .call(py, move |v| pending.update(v, |v| v.save(path)))
    }

    fn count(&self, py: Python<'_>, filter: Option<String>) -> PyResult<usize> {
        self.0
            .call(py, move |file| Ok(file.count(filter.as_deref())?))
    }
    #[pyo3(signature=(filter, columns, order))]
    fn frame<'py>(
        &self,
        py: Python<'py>,
        filter: Option<String>,
        columns: Option<Vec<String>>,
        order: Option<String>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let data = self
            .0
            .call(py, move |file| frame(file, filter, columns, order))?;
        let out = PyDict::new(py);
        for col in data {
            let state_name = col.state_name();
            let kind = col.values.kind();
            match col.values {
                Values::Partners(v) => {
                    let values = crate::convert::json_value_to_py(py, serde_json::json!(v))?;
                    out.set_item(&col.name, (kind, values))?;
                }
                Values::Text(v) => add(&out, &col.name, kind, v)?,
                Values::Number(v) => add(&out, &col.name, kind, v)?,
                Values::Boolean(v) => add(&out, &col.name, kind, v)?,
                Values::Integer(v) => add(&out, &col.name, kind, v)?,
            }
            if !col.states.is_empty() {
                add(&out, &state_name, "string", col.states)?;
            }
        }
        Ok(out)
    }
}

fn add<'py, T: IntoPyObject<'py>>(
    out: &Bound<'py, PyDict>,
    name: &str,
    kind: &str,
    values: Vec<T>,
) -> PyResult<()> {
    let py = out.py();
    let list = PyList::empty(py);
    let mut iter = values.into_iter();
    while iter.len() > 0 {
        py.check_signals()?;
        let chunk = PyList::new(py, iter.by_ref().take(65_536))?;
        list.call_method1("extend", (chunk,))?;
    }
    out.set_item(name, (kind, list))
}

#[pyclass]
pub(crate) struct NativeStream(Worker<Stream>);

#[pymethods]
impl NativeStream {
    fn check_owner(&self) -> PyResult<()> {
        self.0.check_owner()
    }

    #[new]
    #[pyo3(signature=(path, client, filter, assembly))]
    fn new(
        py: Python<'_>,
        path: PathBuf,
        client: Option<&crate::NativeClient>,
        filter: Option<String>,
        assembly: Option<String>,
    ) -> PyResult<Self> {
        let client = client.map(|c| c.client.clone());
        Worker::open(
            py,
            |stream, _| stream,
            move |cancel| Stream::open(path, client, filter, assembly, cancel),
        )
        .map(Self)
    }

    fn next<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |stream| stream.read_row())
    }

    fn save<'py>(&self, py: Python<'py>, path: PathBuf) -> PyResult<Bound<'py, PyAny>> {
        let reply = self.0.call(py, move |stream| stream.save(path))?;
        crate::convert::json_value_to_py(py, reply)
    }
}

#[pyclass]
pub(crate) struct NativeTable(Worker<(Table, Option<Client>)>);

#[pymethods]
impl NativeTable {
    fn check_owner(&self) -> PyResult<()> {
        self.0.check_owner()
    }

    #[new]
    #[expect(
        clippy::too_many_arguments,
        reason = "Pass each open_table choice directly to Rust"
    )]
    #[pyo3(signature=(path,client,sheet,assembly,on,header_row,gene,transcript,dna,protein,class))]
    fn new(
        py: Python<'_>,
        path: PathBuf,
        client: Option<&crate::NativeClient>,
        sheet: Option<String>,
        assembly: Option<String>,
        on: Option<String>,
        header_row: Option<usize>,
        gene: Option<String>,
        transcript: Option<String>,
        dna: Option<String>,
        protein: Option<String>,
        class: Option<String>,
    ) -> PyResult<Self> {
        let client = client.map(|c| c.client.clone());
        Worker::open(
            py,
            |(file, client): (Table, _), cancel| (file.with_cancel(cancel), client),
            move |cancel| {
                let columns = Choice {
                    gene,
                    transcript,
                    dna,
                    protein,
                    class,
                    header_row,
                    ..Choice::default()
                };
                let file = file_worker::open_table(path, sheet, assembly, on, columns, cancel)?;
                Ok((file, client))
            },
        )
        .map(Self)
    }
    fn plan<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let plan = self.0.call(py, |(file, client)| {
            file_worker::plan(file, client.as_ref())
        })?;
        crate::convert::json_value_to_py(py, plan)
    }
    fn annotate(&self, py: Python<'_>) -> PyResult<()> {
        self.0.call(py, |(file, client)| {
            file.annotate(client.as_ref())?;
            Ok(())
        })
    }
    fn save<'py>(&self, py: Python<'py>, path: PathBuf) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, move |(file, _)| Ok(file.save(path)?))
    }
    fn rows<'py>(&self, py: Python<'py>, from: usize) -> PyResult<Bound<'py, PyAny>> {
        self.0
            .call(py, move |(file, _)| file_worker::page(file, from))
            .and_then(|rows| crate::convert::json_value_to_py(py, rows))
    }
    fn correct<'py>(
        &self,
        py: Python<'py>,
        row: usize,
        text: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        let value = self
            .0
            .call(py, move |(file, _)| encode(file.correct(row, &text)?))?;
        crate::convert::json_value_to_py(py, value)
    }
    fn restore<'py>(&self, py: Python<'py>, row: usize) -> PyResult<Bound<'py, PyAny>> {
        let value = self
            .0
            .call(py, move |(file, _)| encode(file.restore(row)?))?;
        crate::convert::json_value_to_py(py, value)
    }
    fn reasons<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |(file, _)| Ok(file.reasons()?))
    }
    fn differences<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |(file, _)| Ok(file.differences()?))
    }
    fn summary<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.0.object(py, |(file, _)| Ok(file.summary()?))
    }
}
