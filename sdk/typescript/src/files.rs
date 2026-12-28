//! Node pulls the replies. A terminating isolate must never receive a native callback.
use crate::{NativeClient, arg_opt_transcripts};
use hgvs_sh::{
    Cancel, Client, Roles, Table, Transcripts, Vcf,
    file_worker::{self as shared, Error, Index, Result, Stream, Worker, parse},
    table::Choice,
    vcf::{FrameColumn, Values},
};
use neon::prelude::{
    Context, FunctionContext, JsBox, JsFunction, JsResult, JsString, JsUndefined, JsValue,
};
use serde_json::Value;
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

enum Reader {
    Index(Box<Vcf>),
    Stream(Box<Stream>, Option<Error>, usize),
    Table(Box<Table>, Option<Box<Client>>),
}

impl Reader {
    fn renew(self, token: Cancel) -> Self {
        match self {
            Self::Index(v) => Self::Index(Box::new(v.with_cancel(token))),
            Self::Table(t, c) => Self::Table(Box::new(t.with_cancel(token)), c),
            Self::Stream(..) => self,
        }
    }

    fn open(
        op: &str,
        args: Value,
        client: Option<Client>,
        transcripts: Transcripts,
        token: Cancel,
    ) -> Result<Self> {
        Ok(match op {
            "openVcf" => {
                transcripts
                    .check()
                    .map_err(|e| Error("invalid_config".into(), e.into(), None))?;
                let (path, sample, ped, roles, assembly): (_, _, _, Option<Roles>, _) =
                    parse(args)?;
                let index = Index {
                    sample,
                    ped,
                    roles: roles.unwrap_or_default(),
                    assembly,
                    transcripts,
                };
                Self::Index(Box::new(index.open(path, client, token)?))
            }
            "streamVcf" => {
                let (path, filter, assembly) = parse(args)?;
                let batch = if client.is_some() || path == std::path::Path::new("-") {
                    1
                } else {
                    4096
                };
                Self::Stream(
                    Box::new(Stream::open(path, client, filter, assembly, token)?),
                    None,
                    batch,
                )
            }
            "openTable" => {
                let (path, sheet, assembly, on, header_row, gene, transcript, dna, protein, class) =
                    parse(args)?;
                let columns = Choice {
                    header_row,
                    gene,
                    transcript,
                    dna,
                    protein,
                    class,
                    ..Choice::default()
                };
                Self::Table(
                    Box::new(shared::open_table(
                        path, sheet, assembly, on, columns, token,
                    )?),
                    client.map(Box::new),
                )
            }
            _ => return Err(closed()),
        })
    }

    fn run(&mut self, op: &str, args: Value, out: &Replies) -> Result<String> {
        match self {
            Self::Index(v) => indexed(v, op, args, out),
            Self::Table(t, c) => table(t, c.as_deref(), op, args, out),
            Self::Stream(s, error, batch) => stream(s, error, *batch, op, args, out),
        }
    }
}

enum Pending {
    Opening(mpsc::Receiver<Result<()>>),
    Reading(mpsc::Receiver<Result<String>>),
}

#[derive(Default)]
struct File {
    worker: Option<Worker<Reader>>,
    pending: Option<Pending>,
    claimed: Arc<AtomicBool>,
}

impl Drop for File {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.interrupt();
        }
    }
}

pub(crate) fn handle(mut cx: FunctionContext) -> JsResult<JsFunction> {
    let file = RefCell::new(File::default());
    JsFunction::new(&mut cx, move |cx| call(cx, &mut file.borrow_mut()))
}

fn call<'a>(mut cx: FunctionContext<'a>, file: &mut File) -> JsResult<'a, JsValue> {
    if cx.is_empty() {
        let reply = match &file.pending {
            Some(Pending::Opening(rx)) => {
                rx.try_recv().map(|result| result.map(|()| "null".into()))
            }
            Some(Pending::Reading(rx)) => rx.try_recv(),
            None => return Ok(cx.string("null").upcast()),
        };
        return match reply {
            Err(mpsc::TryRecvError::Empty) => Ok(cx.undefined().upcast()),
            Err(mpsc::TryRecvError::Disconnected) => {
                cx.throw_error("File worker stopped. Reopen the file.")
            }
            Ok(Ok(text)) => Ok(cx.string(text).upcast()),
            Ok(Err(Error(code, message, _))) if code == "unsafe_integer" => {
                cx.throw_range_error(message)
            }
            Ok(Err(Error(code, message, row))) => {
                let error =
                    serde_json::json!({"code":code,"message":message,"firstUnfinished":row});
                Ok(cx.string(format!("!{error}")).upcast())
            }
        };
    }
    let op = cx.argument::<JsString>(0)?.value(&mut cx);
    match op.as_str() {
        "release" => file.pending = None,
        "close" => file.worker = None,
        "cancel" => {
            // Only the side that claims a queued request can start it.
            if matches!(file.pending, Some(Pending::Reading(_)))
                && !file.claimed.swap(true, Ordering::AcqRel)
            {
                return Ok(cx.boolean(true).upcast());
            }
            if let Some(worker) = &file.worker {
                worker.interrupt();
            }
        }
        _ => {
            let args = cx.argument::<JsString>(1)?.value(&mut cx);
            let args = move || {
                serde_json::from_str(&args).map_err(|e| Error("usage".into(), e.to_string(), None))
            };
            if let Some(worker) = &file.worker {
                let (tx, rx) = mpsc::sync_channel(1);
                let claimed = Arc::<AtomicBool>::default();
                file.claimed = claimed.clone();
                file.pending = Some(Pending::Reading(rx));
                if let Err(e) = worker.call(move |reader| {
                    if !claimed.swap(true, Ordering::AcqRel) {
                        let result = args().and_then(|a| reader.run(&op, a, &tx));
                        let _ = tx.send(result);
                    }
                    Ok(())
                }) {
                    return cx.throw_error(e.1);
                }
            } else {
                let client = match cx.argument_opt(2) {
                    Some(v) if !v.is_a::<JsUndefined, _>(&mut cx) => Some(
                        v.downcast_or_throw::<JsBox<NativeClient>, _>(&mut cx)?
                            .client
                            .clone(),
                    ),
                    _ => None,
                };
                let transcripts = arg_opt_transcripts(&mut cx, 3)?;
                let opened = Worker::open(Reader::renew, move |token| {
                    let transcripts =
                        transcripts.map_err(|msg| Error("invalid_config".into(), msg, None))?;
                    Reader::open(&op, args()?, client, transcripts, token)
                });
                match opened {
                    Ok((worker, ready)) => {
                        file.worker = Some(worker);
                        file.pending = Some(Pending::Opening(ready));
                    }
                    Err(e) => return cx.throw_error(e.to_string()),
                }
            }
        }
    }
    Ok(cx.undefined().upcast())
}

fn encode(value: impl serde::Serialize) -> Result<String> {
    checked(&shared::encode(value)?)
}

// Check numbers before JSON formatting. Menu bounds and quality are floats
// even when their value is an integer. Identifiers stored as text stay text.
fn checked(value: &Value) -> Result<String> {
    fn safe(value: &Value) -> bool {
        match value {
            Value::Number(n) => n
                .as_f64()
                .is_some_and(|n| n.abs() < 9_007_199_254_740_992.0),
            Value::Array(items) => items.iter().all(safe),
            Value::Object(fields) => fields.values().all(safe),
            _ => true,
        }
    }
    if !safe(value) {
        return Err(Error(
            "unsafe_integer".into(),
            "File integer outside the safe JavaScript range.".into(),
            None,
        ));
    }
    Ok(value.to_string())
}

fn closed() -> Error {
    Error(
        "usage".into(),
        "The file is closed. Open a separate reader.".into(),
        None,
    )
}

const PAGE: usize = 2048;
const PAGE_BYTES: usize = 128 * 1024;

type Replies = mpsc::SyncSender<Result<String>>;

// Keep at most one page waiting for JS. A dropped receiver stops production.
fn pages(out: &Replies, items: impl Iterator<Item = Result<String>>) -> Result<()> {
    let mut page = String::from("+[");
    for (i, item) in items.enumerate() {
        let text = item?;
        if i != 0 && (i % PAGE == 0 || page.len() + text.len() + 2 > PAGE_BYTES) {
            page.push(']');
            out.send(Ok(page)).map_err(|_| closed())?;
            page = String::from("+[");
        }
        if page.len() > 2 {
            page.push(',');
        }
        page.push_str(&text);
    }
    if page.len() > 2 {
        page.push(']');
        out.send(Ok(page)).map_err(|_| closed())?;
    }
    Ok(())
}

fn indexed(v: &mut Vcf, op: &str, args: Value, out: &Replies) -> Result<String> {
    match op {
        "count" => encode(v.count(parse::<Option<String>>(args)?.as_deref())?),
        "choices" => encode(v.choices(&parse::<String>(args)?)?),
        "diagram" => {
            let (kind, within, who) = parse(args)?;
            checked(&shared::diagram(v, kind, within, who)?)
        }
        "progress" => encode(v.progress()),
        "unreadable" => encode(v.unreadable()),
        "notes" => {
            pages(out, v.notes().into_iter().map(encode))?;
            Ok("[]".into())
        }
        "noteCounts" => encode(v.note_counts()),
        "setNote" => {
            let (row, alt, note): (_, String, String) = parse(args)?;
            v.set_note(row, &alt, &note)?;
            encode(v.note_counts().unsaved)
        }
        "save" => {
            v.save(parse::<String>(args)?)?;
            encode(v.note_counts().unsaved)
        }
        "rows" => {
            let (filter, columns, order) = parse(args)?;
            let frame = shared::frame(v, filter, columns, order)?;
            let mut start = 0;
            let mut count = PAGE;
            while let Some(page) = chunk(&frame, start, count)? {
                if page.len() > PAGE_BYTES && count > 1 {
                    count /= 2;
                    continue;
                }
                out.send(Ok(page)).map_err(|_| closed())?;
                start += count;
            }
            Ok("[]".into())
        }
        _ => Err(closed()),
    }
}

// Transpose only a bounded number of rows per turn. Never pass a null through a numeric array.
fn chunk(frame: &[FrameColumn], start: usize, count: usize) -> Result<Option<String>> {
    fn slice<T>(v: &[T], start: usize, count: usize) -> &[T] {
        let rest = v.get(start..).unwrap_or_default();
        rest.get(..count).unwrap_or(rest)
    }
    let mut data = Vec::new();
    for col in frame {
        let values = match &col.values {
            Values::Partners(v) => encode(slice(v, start, count))?,
            Values::Text(v) => encode(slice(v, start, count))?,
            Values::Integer(v) => encode(slice(v, start, count))?,
            Values::Boolean(v) => encode(slice(v, start, count))?,
            Values::Number(v) => encode(slice(v, start, count))?,
        };
        if values == "[]" {
            break;
        }
        data.push(format!("{}:{values}", encode(&col.name)?));
        if !col.states.is_empty() {
            data.push(format!(
                "{}:{}",
                encode(col.state_name())?,
                encode(slice(&col.states, start, count))?
            ));
        }
    }
    Ok((!data.is_empty()).then(|| format!("+{{{}}}", data.join(","))))
}

fn stream(
    s: &mut Stream,
    error: &mut Option<Error>,
    batch: usize,
    op: &str,
    args: Value,
    out: &Replies,
) -> Result<String> {
    if op == "save" {
        return checked(&s.save(parse(args)?)?);
    }
    if let Some(e) = error.take() {
        return Err(e);
    }
    let mut rows = Vec::new();
    for _ in 0..batch {
        match s.read_row().and_then(|r| r.map(encode).transpose()) {
            Ok(Some(row)) => rows.push(row),
            Ok(None) => break,
            Err(e) if rows.is_empty() => return Err(e),
            Err(e) => {
                *error = Some(e);
                break;
            }
        }
    }
    if let [row] = rows.as_slice() {
        return Ok(format!("[{row}]"));
    }
    pages(out, rows.into_iter().map(Ok))?;
    Ok("[]".into())
}

fn table(
    t: &mut Table,
    client: Option<&Client>,
    op: &str,
    args: Value,
    out: &Replies,
) -> Result<String> {
    match op {
        "plan" => {
            let mut plan = shared::plan_parts(t, client)?;
            pages(out, plan.to_send.names.drain(..).map(encode))?;
            encode(plan)
        }
        "annotate" => {
            t.annotate(client)?;
            encode(())
        }
        "rows" => {
            let mut start = 0;
            loop {
                let Value::Array(page) = shared::page(t, start)? else {
                    return Err(closed());
                };
                if page.is_empty() {
                    return Ok("[]".into());
                }
                start += page.len();
                pages(out, page.iter().map(checked))?;
            }
        }
        "correct" => {
            let (row, text): (_, String) = parse(args)?;
            encode(t.correct(row, &text)?)
        }
        "restore" => encode(t.restore(parse(args)?)?),
        "reasons" => encode(t.reasons()?),
        "differences" => {
            pages(out, t.differences()?.into_iter().map(encode))?;
            Ok("[]".into())
        }
        "summary" => encode(t.summary()?),
        "save" => encode(t.save(parse::<String>(args)?)?),
        _ => Err(closed()),
    }
}
