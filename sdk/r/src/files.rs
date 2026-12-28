//! Only owned options go to the reader. Only R's thread ever touches an SEXP.
use crate::{
    convert::json_value_to_owned,
    errors::{error_envelope, local_error_envelope, ok_extptr_envelope},
    ffi::NativeClient,
    frames::{self, Answer, Fill, Transfer},
    opt_i64, opt_string, opt_string_vec, opt_transcripts,
};
use hgvs_sh::{
    Cancel, Client, ErrorEnvelope, Failure, Table, Vcf,
    file_worker::{self, Edits, Index, Stream, Worker, encode},
    table::Choice,
};
use savvy::{ListSexp, OwnedListSexp, OwnedStringSexp, Result, Sexp, savvy};
use serde_json::Value;
use std::{
    fmt,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

enum Reader {
    Index(Box<Vcf>),
    Stream(Option<Box<Stream>>, Option<file_worker::Error>),
    Table(Box<Table>, Option<Box<Client>>),
}

impl Reader {
    fn renew(self, token: Cancel) -> Self {
        match self {
            Self::Table(t, c) => Self::Table(Box::new(t.with_cancel(token)), c),
            Self::Stream(..) => self,
            Self::Index(v) => Self::Index(Box::new(v.with_cancel(token))),
        }
    }
}

enum Pending {
    Opening(Receiver<file_worker::Result<()>>),
    Working(Receiver<file_worker::Result<Answer>>),
    Converting(Fill),
}

/// One R external pointer, used only in the process which opened it.
#[savvy]
pub struct NativeFile {
    worker: Option<Worker<Reader>>,
    pending: Option<Pending>,
    edits: Edits,
}

impl fmt::Debug for NativeFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeFile").finish_non_exhaustive()
    }
}

impl Drop for NativeFile {
    fn drop(&mut self) {
        // A fork has no worker thread. Do not touch locks inherited from it.
        if self.worker.as_ref().is_some_and(|w| !w.is_owner()) {
            std::mem::forget(self.worker.take());
            std::mem::forget(self.pending.take());
        }
    }
}

fn required(opts: &ListSexp, key: &str) -> std::result::Result<String, Failure> {
    opt_string(opts, key)?.ok_or_else(|| crate::config_failure(&format!("Missing {key}.")))
}

fn open(opts: ListSexp, client: Option<&NativeClient>) -> std::result::Result<NativeFile, Failure> {
    let path = required(&opts, "path")?.into();
    let client = client.map(|c| c.inner.current_client()).transpose()?;
    let assembly = opt_string(&opts, "assembly")?;
    let (worker, ready) = match required(&opts, "kind")?.as_str() {
        "hgvs_stream" => {
            let filter = opt_string(&opts, "filter")?;
            Worker::open(Reader::renew, move |token| {
                Ok(Reader::Stream(
                    Some(Box::new(Stream::open(
                        path, client, filter, assembly, token,
                    )?)),
                    None,
                ))
            })
        }
        "hgvs_table" => {
            let sheet = opt_string(&opts, "sheet")?;
            let on = opt_string(&opts, "on")?;
            let columns = Choice {
                header_row: number(&opts, "header_row")?,
                gene: opt_string(&opts, "gene")?,
                transcript: opt_string(&opts, "transcript")?,
                dna: opt_string(&opts, "dna")?,
                protein: opt_string(&opts, "protein")?,
                class: opt_string(&opts, "class")?,
                ..Choice::default()
            };
            Worker::open(Reader::renew, move |token| {
                Ok(Reader::Table(
                    Box::new(file_worker::open_table(
                        path, sheet, assembly, on, columns, token,
                    )?),
                    client.map(Box::new),
                ))
            })
        }
        _ => {
            let transcripts = opt_transcripts(&opts)?;
            transcripts.check().map_err(crate::config_failure)?;
            let index: Index = Index {
                roles: ["child", "father", "mother", "sex", "tumor", "normal"]
                    .into_iter()
                    .map(|k| Ok((k.to_owned(), opt_string(&opts, k)?)))
                    .collect::<std::result::Result<_, Failure>>()?,
                ped: opt_string(&opts, "ped")?.map(Into::into),
                sample: opt_string(&opts, "sample")?,
                assembly,
                transcripts,
            };
            Worker::open(Reader::renew, move |token| {
                Ok(Reader::Index(Box::new(index.open(path, client, token)?)))
            })
        }
    }
    .map_err(|e| crate::config_failure(&e.to_string()))?;
    Ok(NativeFile {
        edits: Edits::default(),
        worker: Some(worker),
        pending: Some(Pending::Opening(ready)),
    })
}

/// Start opening a file without blocking R.
#[savvy]
pub fn hgvs_file_open(opts: ListSexp, client: Option<&NativeClient>) -> Result<Sexp> {
    match open(opts, client) {
        Ok(file) => ok_extptr_envelope(file)?.into(),
        Err(e) => error_envelope(e, None, None)?.into(),
    }
}

fn file_error(e: file_worker::Error) -> Result<Sexp> {
    let failure = Failure {
        status: None,
        body: Box::new(ErrorEnvelope::new(&e.0, &e.1)),
    };
    error_envelope(failure, None, e.2)?.into()
}

fn success(value: crate::convert::OwnedValue) -> Result<Sexp> {
    let mut out = OwnedListSexp::new(2, true)?;
    out.set_name_and_value(0, "state", OwnedStringSexp::try_from_scalar("ok")?)?;
    out.set_name_and_value(1, "value", value)?;
    out.into()
}

fn poll(file: &mut NativeFile) -> Result<Sexp> {
    let wait = Duration::from_millis(4);
    let Some(mut pending) = file.pending.take() else {
        return local_error_envelope("usage", "No pending file operation.")?.into();
    };
    let result = match &mut pending {
        Pending::Opening(rx) => rx
            .recv_timeout(wait)
            .map(|r| r.map(|()| Answer::Object(Value::Null))),
        Pending::Working(rx) => rx.recv_timeout(wait),
        Pending::Converting(out) => {
            if let Some(value) = out()? {
                return success(value);
            }
            Err(RecvTimeoutError::Timeout)
        }
    };
    match result {
        Ok(Ok(Answer::Object(value @ (Value::Array(_) | Value::Object(_))))) => {
            file.pending = Some(Pending::Converting(frames::json(value)))
        }
        Ok(Ok(Answer::Object(value))) => return success(json_value_to_owned(value)?),
        Ok(Ok(Answer::Frame(cols, lists))) => {
            file.pending = Some(Pending::Converting(Transfer::frame(cols, lists)?))
        }
        Ok(Err(e)) => return file_error(e),
        Err(RecvTimeoutError::Timeout) => file.pending = Some(pending),
        Err(_) => {
            return local_error_envelope(
                "connection_error",
                "File worker stopped. Reopen the file.",
            )?
            .into();
        }
    }
    Ok(savvy::NullSexp.into())
}

/// Start a question or take one bounded step toward its answer.
#[savvy]
pub fn hgvs_file_call(file: &mut NativeFile, op: &str, opts: ListSexp) -> Result<Sexp> {
    let Some(worker) = &file.worker else {
        if op == "close" {
            return Ok(savvy::NullSexp.into());
        }
        return local_error_envelope("file_closed", "The file is closed.")?.into();
    };
    match op {
        "poll" => return poll(file).or_else(|e| crate::convert::conversion_error(e)?.into()),
        "cancel" => {
            if let Some(pending) = file.pending.take() {
                if !matches!(pending, Pending::Converting(_)) {
                    worker.interrupt();
                }
                if let Pending::Working(rx) = pending {
                    let _ = rx.recv_timeout(Duration::from_millis(12));
                }
            }
            return Ok(savvy::NullSexp.into());
        }
        "close" => {
            file.worker = None;
            return savvy::OwnedLogicalSexp::try_from_scalar(file.edits.unsaved() > 0)?.into();
        }
        _ => {}
    }
    let task = match task(op, opts, file.edits.clone()) {
        Ok(task) => task,
        Err(e) => return error_envelope(e, None, None)?.into(),
    };
    match worker.call(task) {
        Ok(rx) => {
            file.pending = Some(Pending::Working(rx));
            Ok(savvy::NullSexp.into())
        }
        Err(e) => file_error(e),
    }
}

fn number(opts: &ListSexp, key: &str) -> std::result::Result<Option<usize>, Failure> {
    opt_i64(opts, key)?
        .map(|n| {
            usize::try_from(n)
                .map_err(|_| crate::config_failure("Expected a non-negative row number."))
        })
        .transpose()
}

type Task = Box<dyn FnOnce(&mut Reader) -> file_worker::Result<Answer> + Send>;

fn task(op: &str, opts: ListSexp, edits: Edits) -> std::result::Result<Task, Failure> {
    let op = op.to_owned();
    let text = |key| opt_string(&opts, key);
    let filter = text("filter")?;
    let columns = opt_string_vec(&opts, "columns")?;
    let order = text("order")?;
    let field = text("field")?;
    let kind = text("kind")?;
    let within = text("within")?;
    let who = text("who")?;
    let row = number(&opts, "row")?;
    let from = number(&opts, "from")?;
    let note = text("note")?;
    let alt = text("alt")?;
    let correction = text("text")?;
    let path = text("path")?;
    Ok(Box::new(move |reader| {
        let usage = || {
            file_worker::Error(
                "usage".into(),
                "Check the file type and required arguments.".into(),
                None,
            )
        };
        let value = match (reader, op.as_str()) {
            (Reader::Index(v), "rows") => {
                return Ok(Answer::Frame(
                    file_worker::frame(v, filter, columns, order)?,
                    vec![],
                ));
            }
            (Reader::Index(v), "count") => encode(v.count(filter.as_deref())?)?,
            (Reader::Index(v), "choices") => encode(v.choices(&field.ok_or_else(usage)?)?)?,
            (Reader::Index(v), "diagram") => {
                file_worker::diagram(v, kind.ok_or_else(usage)?, within, who)?
            }
            (Reader::Index(v), "notes") => encode(v.notes())?,
            (Reader::Index(v), "note_counts") => encode(v.note_counts())?,
            (Reader::Index(v), "progress") => encode(v.progress())?,
            (Reader::Index(v), "unreadable") => encode(v.unreadable())?,
            (Reader::Index(v), "set_note") => {
                let (i, a, n) = (
                    row.ok_or_else(usage)?,
                    alt.ok_or_else(usage)?,
                    note.ok_or_else(usage)?,
                );
                edits.update(v, |v| v.set_note(i, &a, &n))?;
                Value::Null
            }
            (Reader::Index(v), "save") => {
                let path = path.ok_or_else(usage)?;
                edits.update(v, |v| v.save(path))?;
                Value::Null
            }
            (Reader::Stream(Some(s), _), "save") => s.save(path.ok_or_else(usage)?.into())?,
            (Reader::Stream(s, error), "next") => return batch(s, error),
            (Reader::Table(t, c), "plan") => file_worker::plan(t, c.as_deref())?,
            (Reader::Table(t, c), "annotate") => {
                t.annotate(c.as_deref())?;
                Value::Null
            }
            (Reader::Table(t, _), "page") => file_worker::page(t, from.ok_or_else(usage)?)?,
            (Reader::Table(t, _), "correct") => {
                encode(t.correct(row.ok_or_else(usage)?, &correction.ok_or_else(usage)?)?)?
            }
            (Reader::Table(t, _), "restore") => encode(t.restore(row.ok_or_else(usage)?)?)?,
            (Reader::Table(t, _), "table_save") => encode(t.save(path.ok_or_else(usage)?)?)?,
            (Reader::Table(t, _), "summary") => encode(t.summary()?)?,
            (Reader::Table(t, _), "differences") => encode(t.differences()?)?,
            (Reader::Table(t, _), "reasons") => encode(t.reasons()?)?,
            _ => return Err(usage()),
        };
        Ok(Answer::Object(value))
    }))
}

// Return complete rows before reporting the first unfinished one on the next call.
fn batch(
    stream: &mut Option<Box<Stream>>,
    error: &mut Option<file_worker::Error>,
) -> file_worker::Result<Answer> {
    if let Some(e) = error.take() {
        return Err(e);
    }
    let Some(s) = stream else {
        return Ok(Answer::Object(Value::Null));
    };
    let mut rows = Vec::new();
    for _ in 0..65_536 {
        let failure = match s.read_row() {
            Ok(Some(row)) => {
                let check = crate::convert::integer;
                match check(row.pos).and_then(|_| check(row.row as u64)) {
                    Ok(_) => {
                        rows.push(row);
                        continue;
                    }
                    Err(e) => {
                        file_worker::Error("limit_exceeded".into(), e.to_string(), Some(row.row))
                    }
                }
            }
            Ok(None) => break,
            Err(e) => e,
        };
        *stream = None;
        if rows.is_empty() {
            return Err(failure);
        }
        *error = Some(failure);
        break;
    }
    if rows.is_empty() {
        return Ok(Answer::Object(Value::Null));
    }
    stream_frame(rows)
}

include!("stream_gen.rs");
