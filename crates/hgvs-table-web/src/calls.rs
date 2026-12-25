//! What the page's script can ask, as JSON.

use crate::lookups::Answered;
use crate::plan::Choices;
use crate::results::Which;
use crate::session::Session;
use serde::{Deserialize, Serialize};
use table_core::table::{Asker, Missing, Refusal};

/// One question from the script.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Call {
    /// Open the file that was handed over.
    Open {
        #[serde(default, rename = "isCsv")]
        is_csv: bool,
        assembly: Option<String>,
        /// The day in UTC, such as 2026-01-31.
        today: String,
    },
    /// The sheets, once they are read.
    Opened,
    Plan {
        #[serde(default)]
        choices: Choices,
    },
    /// The plan, once the table is read.
    Planned,
    Step,
    NextRequest {
        most: Option<usize>,
        /// The page's time, in milliseconds. Here and below.
        #[serde(default)]
        now: u64,
    },
    Reply {
        id: u32,
        status: u16,
        body: String,
        wait: Option<u64>,
        #[serde(default)]
        now: u64,
    },
    Lose {
        id: u32,
        message: Option<String>,
        #[serde(default)]
        now: u64,
    },
    Stop {
        id: u32,
    },
    Retry,
    Progress,
    Correct {
        row: usize,
        text: Option<String>,
    },
    Rows(Which),
    Reasons,
    Differences,
    Summary,
    Save {
        #[serde(rename = "as")]
        form: Option<String>,
    },
    /// The finished file, once it is made.
    Saved,
}

/// Why something can't be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Fault {
    code: &'static str,
    message: String,
    /// What a person has to choose.
    #[serde(skip_serializing_if = "Option::is_none")]
    missing: Option<&'static str>,
}

impl Fault {
    pub(crate) fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            missing: None,
        }
    }
}

/// The name of what a person has to choose.
pub(crate) fn missing(refusal: &Refusal) -> Option<&'static str> {
    refusal.missing.map(|missing| match missing {
        Missing::Gene => "gene",
        Missing::Changes => "changes",
        Missing::Assembly(_) | Missing::ColumnAssembly(_) => "assembly",
    })
}

impl From<&Refusal> for Fault {
    fn from(refusal: &Refusal) -> Self {
        Self {
            missing: missing(refusal),
            ..Self::new("nothing_to_ask", &refusal.advice(Asker::Page))
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer<T> {
    Ok(T),
    Fault(Fault),
}

fn write<T: Serialize>(answer: Result<T, Fault>) -> String {
    let answer = match answer {
        Ok(found) => Answer::Ok(found),
        Err(fault) => Answer::Fault(fault),
    };
    serde_json::to_string(&answer).unwrap_or_default()
}

/// Everything behind one file, from the first question to the last.
#[derive(Debug, Default)]
pub struct Calls {
    file: Vec<u8>,
    session: Option<Session>,
}

impl Calls {
    /// Take the file. Nothing is read yet.
    pub fn take(&mut self, file: Vec<u8>) -> String {
        self.file = file;
        self.session = None;
        write(Ok(()))
    }

    /// The bytes of the finished file.
    pub fn file(&self) -> &[u8] {
        self.session.as_ref().map_or(&[], Session::saved_bytes)
    }

    /// Answer a question as JSON: what was asked for as `ok`, null as long as it needs another
    /// step, or the reason why not as `fault`.
    pub fn call(&mut self, typed: &[u8]) -> String {
        let call = match serde_json::from_slice(typed) {
            Ok(call) => call,
            Err(error) => {
                let message = format!("This package doesn't know the question: {error}.");
                return write::<()>(Err(Fault::new("bad_call", &message)));
            }
        };
        if let Call::Open {
            is_csv,
            assembly,
            today,
        } = call
        {
            let file = std::mem::take(&mut self.file);
            let opened = Session::open(file, is_csv, assembly.as_deref(), today);
            return write(opened.map(|session| self.session = Some(session)));
        }
        match &mut self.session {
            Some(session) => answer(session, call),
            None => write::<()>(Err(Fault::new("closed", "No file is open."))),
        }
    }
}

fn answer(session: &mut Session, call: Call) -> String {
    match call {
        Call::Open { .. } => write(Ok(())),
        Call::Opened => write(session.opened()),
        Call::Plan { choices } => write(session.plan(choices)),
        Call::Planned => write(session.planned()),
        Call::Step => write(Ok(session.step())),
        Call::NextRequest { most, now } => write(session.next_request(most, now)),
        Call::Reply {
            id,
            status,
            body,
            wait,
            now,
        } => {
            let answered = Answered {
                status,
                body: &body,
                wait,
                now,
            };
            session.receive(id, &answered);
            write(Ok(()))
        }
        Call::Lose { id, message, now } => {
            session.lookups().lose(id, message, now);
            write(Ok(()))
        }
        Call::Stop { id } => {
            session.lookups().stop(id);
            write(Ok(()))
        }
        Call::Retry => {
            session.retry();
            write(Ok(()))
        }
        Call::Progress => write(session.progress()),
        Call::Correct { row, text } => write(session.correct(row, text.as_deref())),
        Call::Rows(which) => write(session.rows(&which)),
        Call::Reasons => write(session.reasons()),
        Call::Differences => write(session.differences()),
        Call::Summary => write(session.summary()),
        Call::Save { form } => write(session.save(form.as_deref())),
        Call::Saved => write(session.saved()),
    }
}
