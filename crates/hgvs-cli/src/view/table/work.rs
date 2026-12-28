//! What takes longer than a key, on a thread of its own. The table goes along, and comes back with
//! the answer.

use hgvs_sh::{
    AboutTable, Asking, Cancel, Client, TableCommand, TableError, TableView,
    table::{Difference, OneReason, Plan, Saved, Summary, Use, Wish, session::words},
};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// What somebody chose: a sheet, and something for each of its tables.
#[derive(Clone, Debug, Default)]
pub(super) struct Choices {
    pub(super) sheet: Option<String>,
    pub(super) tables: BTreeMap<usize, Wish>,
}

#[derive(Clone, Debug)]
pub(super) enum Task {
    /// With a yes from the command line to everything.
    Open(PathBuf, bool),
    Plan(Choices),
    /// Ask for what is still open. True if somebody said yes to the plan just now.
    LookUp(bool),
    /// Read this text for a row, or without one what the file says. The last word is whether it is
    /// looked up too, and then only that.
    Row(usize, String, bool),
    /// Whether another file may go for it.
    Save(PathBuf, bool),
}

#[derive(Debug)]
pub(super) struct Sheet {
    pub(super) name: String,
    pub(super) is_hidden: bool,
    pub(super) is_taken: bool,
    pub(super) changes: Option<usize>,
}

/// What was read from one table.
#[derive(Debug)]
pub(super) struct Part {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) header_row: usize,
    pub(super) build: String,
    pub(super) about: AboutTable,
    /// What each column is for, its number, and whether something of it is sent.
    pub(super) columns: Vec<(Use, usize, bool)>,
    /// Every column by its heading.
    pub(super) names: Vec<String>,
    /// The first rows.
    pub(super) rows: Vec<Vec<String>>,
    /// What of it stays here.
    pub(super) stays: Vec<String>,
    /// Why nothing of it can be looked up.
    pub(super) message: Option<String>,
}

/// Everything that is known before something is sent.
#[derive(Debug)]
pub(super) struct Planned {
    pub(super) sheets: Vec<Sheet>,
    pub(super) parts: Vec<Part>,
    /// How many variants are still to be looked up.
    pub(super) texts: usize,
    /// Whether nothing at all is left to ask.
    pub(super) is_done: bool,
    /// Whether somebody said yes to all that goes out.
    pub(super) is_agreed: bool,
    /// What goes to the service, and what can follow.
    pub(super) says: Vec<String>,
    pub(super) fault: Option<String>,
    /// Why our columns have no room in the workbook.
    pub(super) no_room: Option<String>,
}

impl Planned {
    fn new(
        plan: &Plan<'_>,
        about: &[AboutTable],
        is_done: bool,
        is_agreed: bool,
        client: Option<&Client>,
    ) -> Self {
        let is_book = !plan.sheets.is_empty();
        let sheets = plan.sheets.iter().map(|sheet| Sheet {
            name: sheet.name.to_owned(),
            is_hidden: sheet.is_hidden,
            is_taken: sheet.is_taken,
            changes: sheet.changes,
        });
        let parts = plan.tables.iter().zip(about).map(|(table, about)| {
            let used = table.columns.iter().map(|one| &one.column);
            let known: BTreeMap<_, _> = used
                .chain(&table.not_sent)
                .map(|column| (column.number, table.called(column)))
                .collect();
            let wide = table.rows.iter().map(|row| row.len()).max();
            let wide = wide.max(known.keys().last().copied()).unwrap_or_default();
            // Of a table that can't be read, nobody knows the headings.
            let name = |number| {
                let place = || format!("Column {}", TableCommand::place(number, is_book));
                known.get(&number).cloned().unwrap_or_else(place)
            };
            let columns = table.columns.iter();
            Part {
                from: table.from,
                to: table.to,
                header_row: table.header_row,
                build: table.assembly.to_owned(),
                about: *about,
                columns: columns
                    .map(|one| (one.of, one.column.number, one.is_sent))
                    .collect(),
                names: (1..=wide).map(name).collect(),
                rows: table.rows.iter().map(|row| row.to_vec()).collect(),
                stays: table.stays(),
                message: table.message.clone(),
            }
        });
        let sent = &plan.to_send;
        let says = client.filter(|_| !is_done).map(|client| {
            let later = sent.later.says().filter(|_| sent.texts > 0);
            let more = [later, words::hidden(plan.hidden_rows)];
            let first = [Some(sent.says(&client.target()))];
            first.into_iter().chain(more).flatten().collect()
        });
        Self {
            parts: parts.collect(),
            sheets: sheets.collect(),
            texts: sent.texts,
            is_done,
            is_agreed,
            says: says.unwrap_or_default(),
            fault: plan.fault.as_ref().map(|fault| fault.message.clone()),
            no_room: plan.no_room.as_ref().map(|fault| fault.message.clone()),
        }
    }
}

/// What came of the rows.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) summary: Summary,
    /// How many rows came to what, in the order of a line about it.
    pub(super) counts: Vec<(usize, &'static str)>,
    pub(super) reasons: Vec<OneReason>,
    pub(super) differences: Vec<Difference>,
    /// Why the look-up ended before its time.
    pub(super) fault: Option<String>,
    /// Something is left that nobody said yes to.
    pub(super) asks: bool,
}

#[derive(Debug)]
pub(super) enum News {
    Plan(Planned),
    Found(Box<Found>, Planned),
    /// Where it is now.
    Saved(PathBuf, Saved),
}

/// The table again, and what came of the task.
#[derive(Debug)]
pub(super) struct Back {
    pub(super) view: Option<Box<TableView>>,
    pub(super) news: Result<News, TableError>,
}

#[derive(Debug)]
pub(super) struct Job {
    pub(super) task: Task,
    cancel: Cancel,
    pub(super) is_stopped: bool,
    told: Arc<Mutex<Option<Asking>>>,
    back: Receiver<Back>,
    pub(super) since: Instant,
    thread: Option<JoinHandle<()>>,
}

type Told = Arc<Mutex<Option<Asking>>>;

fn plan(view: &mut TableView, client: Option<&Client>) -> Result<Planned, TableError> {
    // Reading it for another build of the service comes first.
    view.plan(client)?;
    view.plan(client)?;
    let (about, is_done, is_agreed) = (view.about_tables()?, view.is_done()?, view.is_agreed()?);
    Ok(Planned::new(
        &view.plan(client)?,
        &about,
        is_done,
        is_agreed,
        client,
    ))
}

fn found(
    view: &mut TableView,
    client: &Client,
    asked: Result<(), TableError>,
) -> Result<News, TableError> {
    // A stop ends the look-up, and not what is said about its answers.
    view.go_on(Cancel::new());
    let (summary, reasons, differences) = view.summary()?;
    let counts = view.counts()?;
    let is = |code: &str| asked.as_ref().is_err_and(|error| error.code() == code);
    let (is_stopped, asks) = (is("cancelled"), is("not_agreed"));
    let fault = asked.err().filter(|_| !is_stopped && !asks);
    let fault = fault.map(|error| error.to_string());
    let found = Found {
        summary,
        counts,
        reasons,
        differences,
        fault,
        asks,
    };
    let plan = plan(view, Some(client))?;
    // Seeing the plan judges nothing anew, so the rows are ready.
    Ok(News::Found(Box::new(found), plan))
}

fn work(
    task: &Task,
    view: &mut TableView,
    client: Option<&Client>,
    told: &Told,
) -> Result<News, TableError> {
    let tell = |asking| *told.lock().unwrap_or_else(PoisonError::into_inner) = Some(asking);
    match (task, client) {
        (Task::Plan(choices), _) => {
            view.choose(choices.sheet.clone(), choices.tables.clone())?;
            plan(view, client).map(News::Plan)
        }
        (Task::LookUp(agreed), Some(client)) => {
            if *agreed {
                view.agree()?;
            }
            let asked = view.look_up(client, None, tell);
            found(view, client, asked)
        }
        (Task::Row(row, text, looks_up), Some(client)) => {
            view.correct(*row, text)?;
            if !looks_up {
                return found(view, client, Ok(()));
            }
            if !text.trim().is_empty() {
                view.agree_to_row(*row)?;
            }
            let asked = view.look_up(client, Some(*row), tell);
            found(view, client, asked)
        }
        (Task::Save(path, replace), _) => {
            let saved = view.save(path, *replace)?;
            let path = path.canonicalize().unwrap_or_else(|_| path.clone());
            Ok(News::Saved(path, saved))
        }
        (Task::Open(..) | Task::LookUp(_) | Task::Row(..), _) => plan(view, client).map(News::Plan),
    }
}

impl Job {
    /// Begin. Only opening a file needs no table.
    pub(super) fn new(
        task: Task,
        view: Option<Box<TableView>>,
        client: Option<Client>,
    ) -> std::io::Result<Self> {
        let (cancel, told, (sender, back)) = (Cancel::new(), Told::default(), mpsc::channel());
        let (stop, tells, does) = (cancel.clone(), told.clone(), task.clone());
        let thread = thread::Builder::new().spawn(move || {
            let view = match (view, &does) {
                (Some(mut view), _) => {
                    view.go_on(stop);
                    Ok(view)
                }
                (None, Task::Open(path, is_agreed)) => {
                    TableView::open(path, *is_agreed, stop).map(Box::new)
                }
                (None, _) => return,
            };
            let _ = sender.send(match view {
                Ok(mut view) => {
                    let news = work(&does, &mut view, client.as_ref(), &tells);
                    view.go_on(Cancel::new());
                    let view = Some(view);
                    Back { view, news }
                }
                Err(error) => Back {
                    view: None,
                    news: Err(error),
                },
            });
        })?;
        Ok(Self {
            task,
            cancel,
            is_stopped: false,
            told,
            back,
            since: Instant::now(),
            thread: Some(thread),
        })
    }

    pub(super) fn stop(&mut self) {
        self.is_stopped = true;
        self.cancel.cancel();
    }

    /// How far a look-up is.
    pub(super) fn told(&self) -> Option<Asking> {
        *self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answer, or none as long as there is none.
    pub(super) fn take(&self, wait: Duration) -> Option<Back> {
        match self.back.recv_timeout(wait) {
            Ok(back) => Some(back),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Back {
                view: None,
                news: Err(std::io::Error::other("The table was lost by a fault of ours.").into()),
            }),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
        if matches!(self.task, Task::Save(..))
            && let Some(thread) = self.thread.take()
        {
            // Until this is over, half a file could stay.
            let _ = thread.join();
        }
    }
}
