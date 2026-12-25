//! What to send next, and what came of it.
//!
//! The shared rules say which questions are open. Here they are cut into requests, and what got no
//! answer goes back to them. No answer that came is ever lost, whatever happens to a later one.

use crate::calls::Fault;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use table_core::limits::{after_refusals, had_no_room, pause, smaller};
use table_core::table::{GeneReply, Need, Questions, Replies, Stage};
use table_core::{
    AnnotationBatchResponse, BatchItem, BatchRequest, ErrorEnvelope, Problem, SearchBatchRequest,
    SearchBatchResponse, ServiceInfo,
};

/// How many texts go into a request if the page doesn't say. A person sees something happen after
/// each, and can stop.
const USUAL: usize = 100;
/// How many failures in a row end the lookup.
const MOST_FAILURES: u32 = 5;
const LOST: &str = "The service can't be reached.";
const CHANGING: &str = "The service is changing its data.";

/// A request for the page to send.
#[derive(Debug, Serialize)]
pub(crate) struct Request {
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
pub(crate) enum Next {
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
pub(crate) struct Waiting {
    message: String,
    /// The page's time, in milliseconds.
    again: u64,
}

/// How far the lookup is.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    /// Texts of the table that have an answer.
    answered: usize,
    /// All texts of the table.
    all: usize,
    /// What is looked up now, and how many texts of it are left.
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'static str>,
    left: usize,
    /// Why nothing is sent at the moment.
    #[serde(skip_serializing_if = "Option::is_none")]
    waiting: Option<Waiting>,
    is_done: bool,
}

/// What the page got for a request.
#[derive(Debug)]
pub(crate) struct Answered<'a> {
    pub(crate) status: u16,
    pub(crate) body: &'a str,
    /// How long the service asks to wait, in milliseconds.
    pub(crate) wait: Option<u64>,
    pub(crate) now: u64,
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
pub(crate) struct Lookups {
    pub(crate) replies: Replies,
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
        Stage::Transcripts | Stage::Genes | Stage::OtherTranscripts => "other_transcripts",
        Stage::OtherBuild => "other_build",
    }
}

fn search(need: &Need) -> SearchBatchRequest {
    SearchBatchRequest::new(need.texts.clone()).assembly(&need.assembly)
}

fn annotate(need: &Need) -> BatchRequest {
    BatchRequest::new(need.texts.clone())
        .assembly(&need.assembly)
        .transcripts(need.transcripts())
        .fields(need.fields())
}

/// The method, the address and the body for a question.
fn write(need: &Need) -> (&'static str, String, Option<String>) {
    let post = |path: &str, body: serde_json::Result<String>| {
        ("POST", path.to_owned(), Some(body.unwrap_or_default()))
    };
    match need.stage {
        Stage::Service => ("GET", "/info".to_owned(), None),
        Stage::Names | Stage::OtherTranscripts | Stage::OtherBuild => {
            post("/search", serde_json::to_string(&search(need)))
        }
        Stage::Frequencies | Stage::Transcripts => {
            post("/annotate", serde_json::to_string(&annotate(need)))
        }
        Stage::Genes => {
            // Only names of genes that we know get here, and they hold no sign to write otherwise.
            let gene = need.texts.concat();
            let path = format!("/gene/{gene}?assembly={}", need.assembly);
            ("GET", path, None)
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(body: &str) -> Result<T, Miss> {
    serde_json::from_str(body).map_err(|_| unreadable())
}

fn unreadable() -> Miss {
    Miss::Fault("The service sent an answer that this page can't read.".to_owned())
}

/// Whether the parts that both name have the same release.
fn agree(one: &BTreeMap<String, String>, other: &BTreeMap<String, String>) -> bool {
    one.iter()
        .all(|(part, release)| other.get(part).is_none_or(|other| other == release))
}

impl Lookups {
    pub(crate) fn new(replies: Replies) -> Self {
        Self {
            replies,
            ..Self::default()
        }
    }

    /// The questions changed. What was answered stays.
    pub(crate) fn ask_anew(&mut self) {
        self.round += 1;
        self.is_old = true;
        self.is_done = false;
        self.counted = None;
    }

    /// Ask again where the service failed, and don't wait any longer.
    pub(crate) fn retry(&mut self) {
        self.replies.forget_faults();
        self.calm();
        self.changes = 0;
        self.fault = None;
        self.ask_anew();
    }

    fn calm(&mut self) {
        self.failures = 0;
        self.waiting = None;
    }

    fn fill(&mut self, questions: &Questions) {
        self.is_old = false;
        self.open = questions.next(&self.replies).and_then(|mut need| {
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
    }

    /// The next request with up to `most` texts. Times are the page's, in milliseconds.
    pub(crate) fn next_request(
        &mut self,
        questions: &Questions,
        most: Option<usize>,
        now: u64,
    ) -> Result<Next, Fault> {
        if let Some(fault) = self.fault.take() {
            self.calm();
            self.changes = 0;
            return Err(fault);
        }
        if self.is_old || self.open.is_none() && self.sent.is_empty() {
            self.fill(questions);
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
        let most = match need.stage {
            Stage::Genes => 1,
            _ => most
                .unwrap_or(USUAL)
                .clamp(1, self.most.unwrap_or(USUAL).max(1)),
        };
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
    pub(crate) fn receive(&mut self, id: u32, answered: &Answered<'_>) -> bool {
        let Some(sent) = self.sent.remove(&id) else {
            return false;
        };
        if sent.data != self.data {
            // It is about data that the service had before.
            self.is_old = true;
            return false;
        }
        match self.read(&sent, answered) {
            Ok(()) => self.calm(),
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
    pub(crate) fn lose(&mut self, id: u32, message: Option<String>, now: u64) {
        if self.sent.remove(&id).is_some() {
            self.is_old = true;
            let message = message.unwrap_or_else(|| LOST.to_owned());
            self.fail(id, message, None, now);
        }
    }

    /// A person stopped it. Its texts are open again.
    pub(crate) fn stop(&mut self, id: u32) {
        if self.sent.remove(&id).is_some() {
            self.is_old = true;
        }
    }

    fn end(&mut self, message: &str) {
        self.waiting = None;
        self.fault = Some(Fault::new("service_failed", message));
    }

    fn fail(&mut self, id: u32, message: String, wait: Option<u64>, now: u64) {
        if self.failures == 0 || id > self.since {
            self.failures += 1;
            self.since = self.last;
        }
        let tries = self.failures.max(self.changes);
        if tries >= MOST_FAILURES {
            self.end(&message);
            return;
        }
        let wait = wait.unwrap_or_default().max(pause(tries, now));
        let again = now.saturating_add(wait);
        self.waiting = Some(Waiting { message, again });
    }

    /// Whether these answers are from the data that the service named. If not, all are asked for
    /// again, because a table with answers from two releases would say one of them for all.
    fn check_data<'a>(
        &mut self,
        assembly: &str,
        mut releases: impl Iterator<Item = &'a BTreeMap<String, String>>,
    ) -> Result<(), Miss> {
        let Some(known) = self.replies.releases(assembly) else {
            return Ok(());
        };
        if releases.all(|releases| agree(known, releases)) {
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
        } = &sent.need;
        let body = answered.body;
        if *stage == Stage::Genes && answered.status == 404 {
            self.replies.listed(assembly, texts.concat(), None);
            return Ok(());
        }
        if answered.status != 200 {
            return self.refused(sent, answered);
        }
        match stage {
            Stage::Service => {
                let info: ServiceInfo = read(body)?;
                self.most = usize::try_from(info.limits.max_batch_size.get()).ok();
                self.replies.hear(&info);
            }
            Stage::Names | Stage::OtherTranscripts | Stage::OtherBuild => {
                let reply: SearchBatchResponse = read(body)?;
                if !reply.matches(texts, assembly) {
                    return Err(unreadable());
                }
                let items = reply.into_checked_items();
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
            Stage::Frequencies | Stage::Transcripts => {
                let reply: AnnotationBatchResponse = read(body)?;
                let (transcripts, fields) = (sent.need.transcripts(), sent.need.fields());
                if !reply.matches(texts, assembly, &transcripts, &fields) {
                    return Err(unreadable());
                }
                let items = reply.into_items();
                let releases = items.iter().filter_map(|item| match item {
                    BatchItem::Ok { result } => Some(&result.releases),
                    BatchItem::Error { .. } => None,
                });
                self.check_data(assembly, releases)?;
                self.keep(texts, items, |replies, text, item| {
                    replies.placed(*stage, assembly, text, item);
                });
            }
            Stage::Genes => {
                let reply: GeneReply = read(body)?;
                if !reply.is_on(assembly) {
                    return Err(unreadable());
                }
                let transcripts = Some(reply.into_accessions());
                self.replies.listed(assembly, texts.concat(), transcripts);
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
            Stage::Genes => self.replies.listed(assembly, input, None),
            Stage::Frequencies | Stage::Transcripts => {
                let item = BatchItem::Error {
                    input: input.clone(),
                    error,
                    more: serde_json::Map::new(),
                };
                self.replies.placed(stage, assembly, input, item);
            }
            Stage::Names | Stage::OtherTranscripts | Stage::OtherBuild => {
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

    pub(crate) fn progress(&mut self, questions: &Questions) -> Progress {
        let replies = &self.replies;
        let counted = self
            .counted
            .get_or_insert_with(|| questions.answered(replies));
        let (answered, all) = *counted;
        let open = self.open.as_ref();
        let sent = self.sent.values().map(|sent| &sent.need);
        let of = open.map(|(need, _)| need).or(sent.clone().next());
        let sent: usize = sent.map(|need| need.texts.len()).sum();
        Progress {
            answered,
            all,
            stage: of.map(|need| word(need.stage)),
            left: open.map_or(0, |(_, texts)| texts.len()) + sent,
            waiting: self.waiting.clone(),
            is_done: self.is_done,
        }
    }
}
