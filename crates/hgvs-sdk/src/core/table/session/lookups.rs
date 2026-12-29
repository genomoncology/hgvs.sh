//! What to send next, and what came of it.
//!
//! The shared rules say which questions are open. Here they are cut into requests, and what got no
//! answer goes back to them. No answer that came is ever lost, whatever happens to a later one.

use super::super::super::grouped;
use super::super::super::limits::{after_refusals, had_no_room, open_requests, pause, smaller};
use super::super::super::{
    AnnotationBatchResponse, BatchItem, ErrorEnvelope, Problem, SearchBatchResponse, ServiceInfo,
    Transcripts,
};
use super::super::{Need, Questions, Replies, Stage, lookup::GNOMAD};
use super::Fault;
use super::agreed::{Sends, not_agreed};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// How many texts go into a request if the page doesn't say. A person sees something happen after
/// each, and can stop.
const USUAL: usize = 100;
/// How many failures in a row end the lookup.
const MOST_FAILURES: u32 = 5;
const LOST: &str = "The service can't be reached.";
const CHANGING: &str = "The service is changing its data.";

/// A request for the page to send.
#[derive(Debug, Serialize)]
pub struct Request {
    id: u32,
    method: &'static str,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    /// How many texts are in it.
    texts: usize,
}

/// What a page gets when it asks for the next request.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Next {
    /// This one.
    Request(Request),
    /// None for so many milliseconds.
    Wait(u64),
    /// None before a reply to one that was sent.
    Busy,
    /// Nothing is left.
    Done,
}

/// A request that is on its way.
#[derive(Debug)]
struct Sent {
    need: Need,
    /// The data and the questions that it belongs to.
    data: u32,
    round: u32,
}

/// Why nothing is sent at the moment.
#[derive(Clone, Debug, Serialize)]
pub(super) struct Waiting {
    message: String,
    /// The page's time, in milliseconds.
    again: u64,
}

/// How far the lookup is.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Texts of the table that have an answer.
    answered: usize,
    /// All texts of the table.
    all: usize,
    /// What is looked up now, and how many texts of it are left.
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'static str>,
    left: usize,
    /// The same to tell a person, once the names are read.
    #[serde(skip_serializing_if = "Option::is_none")]
    says: Option<String>,
    /// Why nothing is sent at the moment.
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting: Option<Waiting>,
    is_done: bool,
}

/// What the page got for a request.
#[derive(Debug)]
pub struct Answered<'a> {
    pub status: u16,
    pub body: &'a str,
    /// How long the service asks to wait, in milliseconds.
    pub wait: Option<u64>,
    pub now: u64,
}

/// Why a request brought nothing.
enum Miss {
    /// It held too much. Its texts come again in smaller ones.
    TooMuch,
    /// Trying again can help.
    Fault(String),
    /// Trying again won't help.
    Refused(String),
}

#[derive(Debug, Default)]
pub struct Lookups {
    pub(super) replies: Replies,
    /// The questions that are open, but for those on their way.
    open: Option<(Need, VecDeque<String>)>,
    sent: BTreeMap<u32, Sent>,
    last: u32,
    /// The most texts that the service takes at once.
    most: Option<usize>,
    /// `open` is from before something changed.
    is_old: bool,
    is_done: bool,
    /// These go up when the service has other data, and when the questions change.
    data: u32,
    round: u32,
    counted: Option<(usize, usize)>,
    failures: u32,
    /// The last request that was sent when the last failure came. Those before it fail with it.
    since: u32,
    changes: u32,
    waiting: Option<Waiting>,
    fault: Option<Fault>,
}

fn word(stage: Stage) -> &'static str {
    match stage {
        Stage::Service => "service",
        Stage::Names => "names",
        Stage::Frequencies => "frequencies",
        Stage::OtherBuild => "other_build",
    }
}

/// The method, the address and the body for a question.
fn write(need: &Need) -> (&'static str, String, Option<String>) {
    let post = |path: &str, body: serde_json::Result<String>| {
        ("POST", path.to_owned(), Some(body.unwrap_or_default()))
    };
    match need.stage {
        Stage::Service => ("GET", "/info".to_owned(), None),
        Stage::Names | Stage::OtherBuild => post("/search", serde_json::to_string(&need.search())),
        Stage::Frequencies => post("/annotate", serde_json::to_string(&need.annotation())),
    }
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, Miss> {
    crate::core::decode_answer(body.as_bytes()).map_err(|_| unreadable())
}

fn unreadable() -> Miss {
    Miss::Fault("The service sent an answer that this page can't read.".to_owned())
}

impl Lookups {
    pub(super) fn new(replies: Replies) -> Self {
        Self {
            replies,
            ..Self::default()
        }
    }

    /// The questions changed. What was answered stays.
    pub(super) fn ask_anew(&mut self) {
        self.round += 1;
        self.is_old = true;
        self.is_done = false;
        self.counted = None;
    }

    /// Ask again where the service failed. A wait goes on, because the service may have asked for it.
    pub(super) fn retry(&mut self, questions: Option<&Questions>) {
        if let Some(questions) = questions {
            questions.retry(&mut self.replies);
        }
        self.failures = 0;
        self.changes = 0;
        self.fault = None;
        self.ask_anew();
    }

    /// See what is open. It fails if that is something that nobody said yes to.
    fn fill(&mut self, questions: &Questions, agreed: &Sends) -> Result<(), Fault> {
        // Without a name there is no reason to ask what the service has.
        let next = questions.next(&self.replies);
        let next = next.filter(|_| questions.has_names());
        if let Some(need) = &next
            && !agreed.may_send(need, questions, &self.replies)
        {
            self.is_old = true;
            return Err(not_agreed());
        }
        self.is_old = false;
        self.open = next.and_then(|mut need| {
            let sent = self.sent.values().filter(|sent| {
                let same = (sent.need.stage, &sent.need.assembly) == (need.stage, &need.assembly);
                same && sent.data == self.data
            });
            let sent: Vec<_> = sent.map(|sent| &sent.need.texts).collect();
            if need.stage == Stage::Service {
                return sent.is_empty().then(|| (need, VecDeque::new()));
            }
            let sent: BTreeSet<_> = sent.into_iter().flatten().collect();
            // They are taken out, so that a request doesn't copy those of all others.
            let texts = std::mem::take(&mut need.texts).into_iter();
            let texts: VecDeque<_> = texts.filter(|text| !sent.contains(text)).collect();
            (!texts.is_empty()).then_some((need, texts))
        });
        Ok(())
    }

    /// The next request with up to `most` texts. Times are the page's, in milliseconds.
    pub(super) fn next_request(
        &mut self,
        questions: &Questions,
        agreed: &Sends,
        most: Option<usize>,
        now: u64,
    ) -> Result<Next, Fault> {
        if let Some(fault) = self.fault.take() {
            self.failures = 0;
            self.changes = 0;
            return Err(fault);
        }
        if self.is_old || self.open.is_none() && self.sent.is_empty() {
            self.fill(questions, agreed)?;
        }
        let Some((need, texts)) = &mut self.open else {
            if !self.sent.is_empty() {
                return Ok(Next::Busy);
            }
            self.is_done = true;
            self.changes = 0;
            return Ok(Next::Done);
        };
        if let Some(waiting) = &self.waiting {
            let left = waiting.again.saturating_sub(now);
            if left > 0 {
                return Ok(Next::Wait(left));
            }
            // One request shows whether the service is back.
            if !self.sent.is_empty() {
                return Ok(Next::Busy);
            }
        }
        let most = most
            .unwrap_or(USUAL)
            .clamp(1, self.most.unwrap_or(USUAL).max(1));
        if self.sent.len() >= open_requests(most) {
            return Ok(Next::Busy);
        }
        let part = Need {
            texts: texts.drain(..most.min(texts.len())).collect(),
            ..Need::clone(need)
        };
        if texts.is_empty() {
            self.open = None;
        }
        let (method, path, body) = write(&part);
        self.last += 1;
        let request = Request {
            id: self.last,
            method,
            path,
            body,
            texts: part.texts.len(),
        };
        let sent = Sent {
            need: part,
            data: self.data,
            round: self.round,
        };
        self.sent.insert(self.last, sent);
        Ok(Next::Request(request))
    }

    /// Take a reply. One for a request that isn't open any more counts for nothing. Returns whether
    /// it showed that the service has other data now, so that every answer before it is gone.
    pub(super) fn receive(&mut self, id: u32, answered: &Answered<'_>) -> bool {
        let Some(sent) = self.sent.remove(&id) else {
            return false;
        };
        if sent.data != self.data {
            // It is about data that the service had before.
            self.is_old = true;
            return false;
        }
        match self.read(&sent, answered) {
            // One that was sent before the last failure doesn't show that the service is back.
            Ok(()) if id <= self.since => {}
            Ok(()) => {
                self.failures = 0;
                self.waiting = None;
            }
            Err(miss) => {
                self.is_old = true;
                match miss {
                    Miss::TooMuch => {}
                    Miss::Fault(message) => {
                        self.fail(id, message, answered.wait, answered.now);
                    }
                    Miss::Refused(message) => self.end(&message),
                }
            }
        }
        sent.data != self.data
    }

    /// No reply came.
    pub fn lose(&mut self, id: u32, message: Option<String>, now: u64) {
        if self.sent.remove(&id).is_some() {
            self.is_old = true;
            let message = message.unwrap_or_else(|| LOST.to_owned());
            self.fail(id, message, None, now);
        }
    }

    /// A person stopped it. Its texts are open again.
    pub fn stop(&mut self, id: u32) {
        if self.sent.remove(&id).is_some() {
            self.is_old = true;
        }
    }

    fn end(&mut self, message: &str) {
        self.fault = Some(Fault::new("service_failed", message));
    }

    fn fail(&mut self, id: u32, message: String, wait: Option<u64>, now: u64) {
        if self.failures == 0 || id > self.since {
            self.failures += 1;
            self.since = self.last;
        }
        let tries = self.failures.max(self.changes);
        let own = if tries < MOST_FAILURES {
            pause(tries, now)
        } else {
            self.end(&message);
            0
        };
        let again = now.saturating_add(wait.unwrap_or_default().max(own));
        // Of several failures, the longest wait counts.
        if again > self.waiting.as_ref().map_or(now, |waiting| waiting.again) {
            self.waiting = Some(Waiting { message, again });
        }
    }

    /// Whether these answers are from the data that the service named. If not, all are asked for
    /// again, because a table with answers from two releases would say one of them for all.
    fn check_data<'a>(
        &mut self,
        assembly: &str,
        mut releases: impl Iterator<Item = &'a BTreeMap<String, String>>,
    ) -> Result<(), Miss> {
        if releases.all(|releases| self.replies.accepts(assembly, releases)) {
            return Ok(());
        }
        self.replies.forget_all();
        self.data += 1;
        self.changes += 1;
        self.counted = None;
        Err(Miss::Fault(CHANGING.to_owned()))
    }

    fn read(&mut self, sent: &Sent, answered: &Answered<'_>) -> Result<(), Miss> {
        let Need {
            stage,
            assembly,
            texts,
            ..
        } = &sent.need;
        let body = answered.body;
        if answered.status != 200 {
            return self.refused(sent, answered);
        }
        match stage {
            Stage::Service => {
                let info: ServiceInfo = read(body)?;
                self.most = usize::try_from(info.limits.max_batch_size.get()).ok();
                self.replies.hear(&info);
            }
            Stage::Names | Stage::OtherBuild => {
                let mut reply: SearchBatchResponse = read(body)?;
                if !reply.matches(texts, assembly) {
                    return Err(unreadable());
                }
                let items = reply.into_items();
                let releases = items.iter().filter_map(|item| match item {
                    BatchItem::Ok { result } => Some(&result.releases),
                    BatchItem::Error { .. } => None,
                });
                self.check_data(assembly, releases)?;
                let answered = self.keep(texts, items, |replies, text, item| {
                    replies.named(assembly, text, item);
                });
                let is_now = *stage == Stage::Names && sent.round == self.round;
                self.counted = self.counted.filter(|_| is_now || *stage != Stage::Names);
                if let Some((done, _)) = self.counted.as_mut().filter(|_| is_now) {
                    *done += answered;
                }
            }
            Stage::Frequencies => {
                let mut reply: AnnotationBatchResponse = read(body)?;
                let fields = [GNOMAD.to_owned()];
                if !reply.matches(texts, assembly, &Transcripts::Canonical, &fields) {
                    return Err(unreadable());
                }
                let items = reply.into_items();
                let releases = items.iter().filter_map(|item| match item {
                    BatchItem::Ok { result } => Some(&result.releases),
                    BatchItem::Error { .. } => None,
                });
                self.check_data(assembly, releases)?;
                self.keep(texts, items, |replies, text, item| {
                    replies.placed(assembly, text, item);
                });
            }
        }
        Ok(())
    }

    /// Keep the answers, but for those that had no room beside the others. Returns how many.
    fn keep<T>(
        &mut self,
        texts: &[String],
        items: Vec<BatchItem<T>>,
        mut note: impl FnMut(&mut Replies, String, BatchItem<T>),
    ) -> usize {
        let refused = items.iter().filter(|item| had_no_room(item)).count();
        let smaller = after_refusals(texts.len(), refused);
        self.most = smaller.or(self.most);
        self.is_old |= smaller.is_some();
        let mut kept = 0;
        for (text, item) in texts.iter().zip(items) {
            if smaller.is_none() || !had_no_room(&item) {
                note(&mut self.replies, text.clone(), item);
                kept += 1;
            }
        }
        kept
    }

    /// The service refused the whole request.
    fn refused(&mut self, sent: &Sent, answered: &Answered<'_>) -> Result<(), Miss> {
        let (texts, status) = (&sent.need.texts, answered.status);
        let error = serde_json::from_str::<ErrorEnvelope>(answered.body);
        let error = error.map_or_else(
            |_| {
                let message = format!("The service answered with the status {status}.");
                ErrorEnvelope::new("service_unavailable", &message).error
            },
            |envelope| envelope.error,
        );
        if let Some(most) = smaller(Some(status), &error, texts.len()) {
            self.most = Some(most);
            return Err(Miss::TooMuch);
        }
        // One text whose answer is too large for the service is refused, like any other.
        if let [text] = texts.as_slice()
            && smaller(Some(status), &error, 2).is_some()
        {
            self.keep_refusal(sent, text, error);
            return Ok(());
        }
        Err(match status {
            429 => Miss::Fault("The service is busy.".to_owned()),
            408 | 425 | 500.. => Miss::Fault("The service isn't working right now.".to_owned()),
            _ => Miss::Refused(error.message),
        })
    }

    fn keep_refusal(&mut self, sent: &Sent, text: &str, error: Problem) {
        let (stage, assembly) = (sent.need.stage, &sent.need.assembly);
        let input = text.to_owned();
        match stage {
            Stage::Service => {}
            Stage::Frequencies => {
                let item = BatchItem::Error {
                    input: input.clone(),
                    error,
                    more: serde_json::Map::new(),
                };
                self.replies.placed(assembly, input, item);
            }
            Stage::Names | Stage::OtherBuild => {
                let item = BatchItem::Error {
                    input: input.clone(),
                    error,
                    more: serde_json::Map::new(),
                };
                self.replies.named(assembly, input, item);
                self.counted = None;
            }
        }
    }

    pub(super) fn progress(&mut self, questions: &Questions) -> Progress {
        let replies = &self.replies;
        let counted = self
            .counted
            .get_or_insert_with(|| questions.answered(replies));
        let (answered, all) = *counted;
        let open = self.open.as_ref();
        let sent = self.sent.values().map(|sent| &sent.need);
        let of = open.map(|(need, _)| need).or(sent.clone().next());
        let sent: usize = sent.map(|need| need.texts.len()).sum();
        let left = open.map_or(0, |(_, texts)| texts.len()) + sent;
        let name = of.and_then(|need| need.stage.name());
        Progress {
            answered,
            all,
            stage: of.map(|need| word(need.stage)),
            left,
            says: name.map(|name| format!("{name}: {} left", grouped(left as u64))),
            waiting: self.waiting.clone(),
            is_done: self.is_done,
        }
    }
}
