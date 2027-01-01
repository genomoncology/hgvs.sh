//! What the page's script can ask, as JSON.

use serde::{Deserialize, Serialize};
use vcf_core::filter::Simple;
use vcf_core::vcf::session::view::{Action, Counts, View as Screen};
use vcf_core::vcf::session::{
    Answered, Ask, ChoicesWish, CountsWish, DiagramKind, DiagramWho, Fault, Form, Named, Session,
    Step, View, Who, conditions, write as write_condition,
};
use vcf_core::vcf::{ListedColumn, Source, TableColumn, present};

/// One question from the script.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Call {
    Open {
        size: u64,
        assembly: Option<String>,
        #[serde(default, rename = "overHeader")]
        over_header: bool,
        ask: Ask,
    },
    Ask {
        ask: Ask,
    },
    Header,
    Progress,
    Step,
    Page(View),
    /// Write a person's own note on a variant, or remove it with an empty text.
    SetNote {
        row: usize,
        alt: String,
        text: String,
    },
    MyNotes,
    /// Whether a call about this row can be answered: it is read, or the file has none for certain.
    /// What is no row number has its answer too. The call itself refuses it.
    KnowsRow {
        #[serde(default)]
        row: serde_json::Value,
    },
    Line {
        row: usize,
    },
    NextLookup {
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
    /// Look up again what got no answer: when its time has come, or at once without a time.
    TryAgain {
        now: Option<u64>,
    },
    ToSave(Form),
    Save {
        #[serde(default)]
        save: u64,
        #[serde(flatten)]
        form: Form,
    },
    NextSaved {
        #[serde(default)]
        save: u64,
    },
    StopSaving {
        #[serde(default)]
        save: u64,
    },
    ConfirmSaved {
        save: u64,
        target: Option<u32>,
    },
    LoseFile {
        message: String,
    },
    State,
    Choices(ChoicesWish),
    Counts(CountsWish),
    Diagram {
        kind: DiagramKind,
        #[serde(default)]
        within: Option<String>,
        #[serde(default)]
        who: Option<DiagramWho>,
    },
    ReadFilter {
        text: String,
    },
    WriteCondition {
        condition: Simple,
    },
    StepView {
        view: Box<Screen>,
        action: Action,
        counts: Option<Counts>,
    },
    ViewerWords,
    PresentVariant {
        variant: present::Variant,
    },
    PresentFrequency {
        reply: String,
    },
    Columns,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer<T> {
    Ok(T),
    Fault(Fault),
}

#[derive(Serialize)]
struct Opened<'a> {
    samples: &'a [String],
    assembly: Option<&'a str>,
    #[serde(flatten)]
    who: Who<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct State {
    has_caught_up: bool,
    is_read: bool,
}

#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    column: ListedColumn,
    #[serde(rename = "looksUp")]
    looks_up: bool,
}

fn columns() -> Vec<Listed> {
    TableColumn::all()
        .map(|column| Listed {
            column: column.into(),
            looks_up: !matches!(column.source(), Source::File),
        })
        .collect()
}

/// The one file that is open, if any, and what the script asks about it.
#[derive(Debug, Default)]
pub struct Calls {
    session: Option<Session>,
    /// The most room for replies, if it isn't the usual one.
    room: Option<usize>,
}

impl Calls {
    /// Keep fewer replies than usual, in bytes. For tests: a page must say the same however often
    /// a reply is gone when it is needed.
    pub fn with_room(room: usize) -> Self {
        Self {
            session: None,
            room: Some(room),
        }
    }

    /// Take the bytes of the file that the last step asked for. Empty is the end of the file.
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        write(self.session().and_then(|session| session.feed(bytes)))
    }

    /// Answer one question. Both are JSON, and the answer holds `ok` or `fault`.
    pub fn call(&mut self, request: &[u8]) -> String {
        match serde_json::from_slice(request) {
            Ok(call) => self.answer(call),
            Err(error) => write::<()>(Err(Fault::new("usage", &error.to_string()))),
        }
    }

    fn session(&mut self) -> Result<&mut Session, Fault> {
        let none = || Fault::new("closed", "No file is open.");
        self.session.as_mut().ok_or_else(none)
    }

    /// The same for what needs the rows. The fault says why they are gone, if they are.
    fn rows(&mut self) -> Result<&mut Session, Fault> {
        let session = self.session()?;
        match session.gone() {
            Some(fault) => Err(fault.clone()),
            None => Ok(session),
        }
    }

    fn answer(&mut self, call: Call) -> String {
        match call {
            Call::Open {
                size,
                assembly,
                over_header,
                ask,
            } => {
                // The memory of the file before it is free for this one.
                self.session = None;
                let opened = Session::new(
                    size,
                    Named {
                        assembly,
                        over_header,
                    },
                    ask,
                );
                write(opened.map(|mut session| {
                    if let Some(room) = self.room {
                        session.limit_replies(room);
                    }
                    self.session = Some(session);
                }))
            }
            Call::Ask { ask } => write(self.session().and_then(|session| session.ask(ask))),
            Call::Header => write(self.session().map(|session| {
                session.header().map(|(header, assembly)| Opened {
                    who: session.who(),
                    samples: header.samples(),
                    assembly,
                })
            })),
            Call::Progress => write(self.session().map(|session| session.progress())),
            Call::Step => write(Ok(self.session.as_mut().map_or(Step::Idle, Session::step))),
            Call::Page(view) => write(self.rows().map(|s| s.page(view))),
            Call::SetNote { row, alt, text } => {
                write(self.rows().and_then(|s| s.set_note(row, &alt, &text)))
            }
            Call::MyNotes => write(self.session().map(|session| session.my_notes())),
            Call::KnowsRow { row } => {
                let session = self.session.as_ref();
                let row = serde_json::from_value(row).ok();
                write(Ok(session.zip(row).is_none_or(|(s, row)| s.knows_row(row))))
            }
            Call::Line { row } => write(self.rows().and_then(|session| session.line(row))),
            Call::NextLookup { most, now } => {
                write(self.session().map(|s| s.next_lookup(most, now)))
            }
            Call::Reply {
                id,
                status,
                body,
                wait,
                now,
            } => {
                let answered = Answered {
                    status,
                    wait,
                    body: &body,
                };
                write(self.session().and_then(|s| s.receive(id, &answered, now)))
            }
            Call::Lose { id, message, now } => {
                write(self.session().map(|s| s.lose(id, message, now)))
            }
            Call::TryAgain { now } => write(self.session().map(|s| s.try_again(now))),
            Call::ToSave(form) => write(self.rows().and_then(|s| s.count_to_save(form))),
            Call::Save { save, form } => write(self.rows().and_then(|s| s.save(save, form))),
            Call::NextSaved { save } => write(self.session().and_then(|s| s.next_saved(save))),
            Call::StopSaving { save } => write(self.session().map(|s| s.stop_saving(save))),
            Call::ConfirmSaved { save, target } => {
                write(self.session().and_then(|s| s.confirm_saved(save, target)))
            }
            Call::LoseFile { message } => {
                let lost = |session: &mut Session| Err::<(), _>(session.lose_file(&message));
                write(self.session().and_then(lost))
            }
            Call::State => write(self.rows().map(|session| State {
                has_caught_up: session.has_caught_up(),
                is_read: session.is_read(),
            })),
            Call::Choices(wish) => write(self.rows().and_then(|s| s.choices(wish))),
            Call::Counts(wish) => write(self.session().and_then(|s| s.counts(wish))),
            Call::Diagram { kind, within, who } => {
                write(self.session().and_then(|s| s.diagram(kind, within, who)))
            }
            Call::ReadFilter { text } => write(conditions(&text)),
            Call::WriteCondition { condition } => write(write_condition(&condition)),
            Call::StepView {
                view,
                action,
                counts,
            } => write(view.step(action, counts)),
            Call::ViewerWords => write(Ok(present::words())),
            Call::PresentVariant { variant } => write(Ok(variant.present())),
            Call::PresentFrequency { reply } => write(Ok(present::frequency(&reply))),
            Call::Columns => write(Ok(columns())),
        }
    }
}

fn write<T: Serialize>(result: Result<T, Fault>) -> String {
    let answer = match result {
        Ok(found) => Answer::Ok(found),
        Err(fault) => Answer::Fault(fault),
    };
    serde_json::to_string(&answer).unwrap_or_default()
}
