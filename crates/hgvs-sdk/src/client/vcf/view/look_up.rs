//! What a viewer has looked up, without anybody waiting for it. Nothing is sent before
//! [`VcfView::look_up`], and then only to the service that it names.

use super::super::Client;
use super::{Action, Question, Result, VcfView, Words};
use crate::client::files::Cancel;
use crate::vcf::session::{Ask, Capabilities, Named, Shown};
use crate::vcf::{Column, Looked, Record, read_columns, read_filter};
use crate::{AnnotationResult, BatchItem, BatchRequest, Failure, ServiceInfo, Transcripts};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// The most variants in one request. To take in the reply may take no longer than a key can wait.
const MOST: usize = 100;
/// So many variants are looked up for a filter or a sort without a word from anybody.
const SHORT: usize = 200;

type Item = BatchItem<AnnotationResult>;

/// What came back on a thread of its own.
#[derive(Debug)]
enum News {
    About(std::result::Result<ServiceInfo, Failure>),
    Batch {
        id: u32,
        took: Duration,
        items: std::result::Result<Vec<Item>, Failure>,
    },
    Whole {
        name: String,
        found: Box<std::result::Result<Item, Failure>>,
    },
}

/// What came of the look-up of one variant with all its transcripts.
#[derive(Debug)]
enum Whole {
    Asked,
    Known(Box<AnnotationResult>),
    /// Why there is nothing. The other says whether it may be asked again.
    Without(String, bool),
}

/// The service that somebody said yes to.
#[derive(Debug)]
pub(super) struct Service {
    client: Arc<Client>,
    cancel: Cancel,
    tell: Sender<News>,
    news: Receiver<News>,
    /// How many requests are on their way.
    open: usize,
    /// The numbers of the batches among them.
    batches: usize,
    /// What it has for the build of the file. None until it says so.
    has: Option<Capabilities>,
    /// The month of its ClinVar.
    clinvar: Option<String>,
    most: usize,
    /// Why it can't be used.
    fault: Option<String>,
    /// How long a request takes.
    pace: Option<Duration>,
    /// Nothing is sent until somebody turns it on again.
    is_paused: bool,
    /// Somebody wants all that the filter and the sort need, or doesn't.
    may_start: Option<bool>,
    /// The diagrams that stood there when somebody said so.
    meant: Vec<super::circles::Sight>,
    whole: BTreeMap<String, Whole>,
}

impl Drop for Service {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Service {
    fn new(client: &Client) -> Self {
        let cancel = Cancel::new();
        let (tell, news) = channel();
        let mut service = Self {
            client: cancel.client(client),
            cancel,
            tell,
            news,
            open: 0,
            batches: 0,
            has: None,
            clinvar: None,
            most: MOST,
            fault: None,
            pace: None,
            is_paused: false,
            may_start: None,
            meant: Vec::new(),
            whole: BTreeMap::new(),
        };
        service.ask_about();
        service
    }

    fn ask_about(&mut self) {
        self.fault = None;
        if !self.send(|client| News::About(client.info())) {
            self.fault = Some(NO_THREAD.to_owned());
        }
    }

    /// Ask on a thread of its own. False if there is none.
    fn send(&mut self, ask: impl FnOnce(&Client) -> News + Send + 'static) -> bool {
        let (client, tell) = (self.client.clone(), self.tell.clone());
        let ask = move || {
            // Nobody hears it if the file is closed.
            let _ = tell.send(ask(&client));
        };
        let thread = std::thread::Builder::new().name("hgvs-look-up".into());
        let is_sent = thread.spawn(ask).is_ok();
        self.open += usize::from(is_sent);
        is_sent
    }

    pub(super) fn has(&self) -> Option<&Capabilities> {
        self.has.as_ref()
    }

    fn may_send(&self) -> bool {
        !self.is_paused && self.has.is_some() && self.open < self.client.open_requests()
    }

    /// Take in what it has for this build.
    fn meet(&mut self, info: &ServiceInfo, build: &str) {
        let Some(found) = info.assemblies.iter().find(|one| one.name == build) else {
            self.fault = Some(format!("The service has nothing for {build}."));
            return;
        };
        let limit = usize::try_from(info.limits.max_batch_size.get()).unwrap_or(MOST);
        self.most = MOST.min(limit);
        let month = |release: &String| crate::clinvar_month(release).into_owned();
        self.clinvar = found.releases.get("clinvar").map(month);
        self.has = Some(Capabilities {
            assembly: build.to_owned(),
            gnomad: found.releases.contains_key("gnomad"),
            hemizygotes: found.fields.iter().any(|name| name == "gnomad.hemizygotes"),
            combinations: info.has_combinations(),
            over_header: false,
        });
    }

    /// Try once more after a failure.
    pub(super) fn recover(&mut self) {
        if self.has.is_none() && self.open == 0 {
            self.ask_about();
        }
    }

    /// About how long it takes to look up so many.
    pub(super) fn time_for(&self, count: usize) -> Option<Duration> {
        let batches = u32::try_from(count.div_ceil(self.most.max(1))).ok()?;
        let at_once = u32::try_from(self.client.open_requests()).ok()?;
        Some(self.pace?.saturating_mul(batches) / at_once.min(batches).max(1))
    }
}

/// A time that nobody can tell better, in words.
pub fn rough_time(time: Duration) -> String {
    match time.as_secs() {
        0..5 => "a few seconds".to_owned(),
        seconds @ 5..=50 => format!("about {} seconds", seconds.div_ceil(10) * 10),
        51..=90 => "about 1 minute".to_owned(),
        seconds => format!("about {} minutes", (seconds / 30).div_ceil(2)),
    }
}

const NO_THREAD: &str = "This computer has no room for another request.";

/// The sentence without its code.
fn message(failure: &Failure) -> String {
    failure.body.error.message.clone()
}

/// The answers, unless the service failed for each of them, as one of another version does.
fn answered(items: Vec<Item>) -> std::result::Result<Vec<Item>, String> {
    let fault = |item: &Item| match item {
        BatchItem::Error { error, .. } if error.is_row_fault() => Some(error.message.clone()),
        _ => None,
    };
    match items.first().and_then(fault) {
        Some(why) if items.len() > 1 && items.iter().all(|one| fault(one).is_some()) => Err(why),
        _ => Ok(items),
    }
}

/// What a viewer does about look-ups at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookingUp {
    /// Nothing is sent.
    Off,
    /// The service hasn't said yet what it has.
    Starting,
    /// The rows on the screen are looked up, and the filter and the sort need no more than that.
    On,
    /// The filter or the sort needs many lookups. See [`VcfView::look_all_up`].
    Waits,
    /// They are being fetched.
    Runs,
    /// Somebody stopped that. What was found stays.
    Stopped,
    /// The service gave no answer. See [`VcfView::try_again`].
    Silent,
}

/// How far the look-ups of a [`VcfView`] are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookUps {
    /// What happens at the moment.
    pub now: LookingUp,
    /// The host and port that they go to. None if nobody turned them on.
    pub address: Option<String>,
    /// The month of the service's ClinVar.
    pub clinvar: Option<String>,
    /// The variants that the filter, the sort and the diagram still need. More can come until the
    /// file is read.
    pub left: usize,
    /// Those of them that the filter and the sort need. Until they are there, rows can be missing.
    pub rows: usize,
    /// Those that they have.
    pub done: usize,
    /// How many got no answer though the service answers for others. They are asked for again only by
    /// [`try_again`](VcfView::try_again).
    pub failed: usize,
    /// About how long the others take, once an answer has shown that.
    pub time: Option<Duration>,
    /// Why there is no answer.
    pub fault: Option<String>,
}

impl VcfView {
    /// Look up the rows on the screen from now on, and what the filter and the sort need. Every
    /// request goes to the address of this client and holds the chromosome, position, bases and
    /// genome build of variants, and nothing else from the file.
    ///
    /// It fails with `assembly_needed` if the header doesn't name the build: see
    /// [`name_build`](Self::name_build). The header must be read before.
    pub fn look_up(&mut self, client: &Client) -> Result<()> {
        let header = self.reader.session.known_header();
        let header = header.ok_or_else(super::super::incomplete)?;
        Ask::file_build(header, self.build.as_deref())?;
        match &mut self.service {
            Some(service) => service.is_paused = false,
            None => self.service = Some(Service::new(client)),
        }
        Ok(())
    }

    /// Send nothing more. What was found stays.
    pub fn stop_looking_up(&mut self) {
        if let Some(service) = &mut self.service {
            service.is_paused = true;
        }
    }

    /// Say which genome build the file is on, because its header doesn't.
    pub fn name_build(&mut self, build: &str) -> Result<()> {
        let header = self.reader.session.known_header();
        let header = header.ok_or_else(super::super::incomplete)?;
        Ask::file_build(header, Some(build))?;
        let people = self.words.as_ref().map(|words| words.people().clone());
        self.words = Some(Words::new(header, people.unwrap_or_default(), Some(build)));
        let named = Named {
            assembly: Some(build.to_owned()),
            over_header: false,
        };
        let ask = self.asked(&self.question);
        self.reader.session.ask_on(named, ask)?;
        self.build = Some(build.to_owned());
        if let Some(about) = &mut self.about {
            about.build = Some(build.to_owned());
        }
        self.known.clear();
        self.drawn.clear();
        Ok(())
    }

    /// Look up everything that the filter, the sort and the diagrams in sight need, however long that
    /// takes.
    pub fn look_all_up(&mut self) {
        self.answer(true);
    }

    /// Stop that, and keep what was found.
    pub fn stop_looking_all_up(&mut self) {
        self.answer(false);
    }

    fn answer(&mut self, may_start: bool) {
        if let Some(service) = &mut self.service {
            service.may_start = Some(may_start);
            service.meant.clone_from(&self.in_sight);
        }
    }

    /// Another diagram needs look-ups. Unless the last answer was about it too, ask.
    pub(super) fn ask_for(&mut self, one: &super::circles::Sight) {
        let service = self.service.as_mut();
        if let Some(service) = service.filter(|service| !service.meant.contains(one)) {
            service.may_start = None;
        }
    }

    /// Another question is asked, and what it needs may take long.
    pub(super) fn wait_for_yes(&mut self) {
        if let Some(service) = &mut self.service {
            service.may_start = None;
            service.meant.clear();
        }
    }

    /// Ask again for what got no answer.
    pub fn try_again(&mut self) -> Result<()> {
        // To ask the same question again forgets what the service failed for.
        let service = self.service.as_ref();
        let before = service.map(|service| (service.may_start, service.meant.clone()));
        self.ask(Action::Show)?;
        if let (Some(service), Some(before)) = (&mut self.service, before) {
            (service.may_start, service.meant) = before;
        }
        self.reader.session.try_again(None);
        self.known.clear();
        self.drawn.clear();
        if let Some(service) = &mut self.service {
            let may_come = |one: &Whole| !matches!(one, Whole::Without(_, true));
            service.whole.retain(|_, one| may_come(one));
            service.recover();
        }
        Ok(())
    }

    /// Whether answers are on their way. [`read_on`](Self::read_on) takes them in.
    pub fn is_waiting(&self) -> bool {
        self.service
            .as_ref()
            .is_some_and(|service| service.open > 0)
            || self.is_saving()
    }

    /// Whether this filter asks for something that has to be looked up.
    pub fn needs_look_ups(line: &str) -> bool {
        let looks_up = |column: Column| column.reply_field().is_some();
        read_filter(line).is_ok_and(|filter| filter.names(&looks_up))
    }

    /// How far the look-ups are.
    pub fn look_ups(&self) -> LookUps {
        let progress = self.progress();
        let service = self.service.as_ref();
        let fault = service.and_then(|service| service.fault.clone());
        let is_quiet = service.is_some_and(|service| service.batches == 0);
        let held = progress.held.as_ref();
        let held = held.filter(|held| is_quiet && held.again.is_some());
        let (silence, failed) = if self.reader.session.is_stopped() {
            (held.map(|held| held.message.clone()), 0)
        } else {
            (None, held.map_or(0, |held| held.variants))
        };
        let left = self.reader.session.to_look_up().saturating_sub(failed);
        LookUps {
            now: self.now(left, silence.is_some()),
            address: service.map(|service| service.client.target()),
            clinvar: service.and_then(|service| service.clinvar.clone()),
            left,
            rows: self.reader.session.rows_to_look_up(),
            done: progress.looked_up,
            failed,
            time: service.and_then(|service| service.time_for(left)),
            fault: fault.or(silence),
        }
    }

    fn now(&self, left: usize, is_held: bool) -> LookingUp {
        match &self.service {
            None => LookingUp::Off,
            Some(service) if service.is_paused => LookingUp::Off,
            Some(service) if service.fault.is_some() || is_held => LookingUp::Silent,
            Some(service) if service.has.is_none() => LookingUp::Starting,
            Some(_) if left == 0 => LookingUp::On,
            Some(service) => match service.may_start {
                Some(false) => LookingUp::Stopped,
                None if !self.is_short() => LookingUp::Waits,
                _ => LookingUp::Runs,
            },
        }
    }

    /// Whether what the filter and the sort need is so little that nobody has to be asked.
    fn is_short(&self) -> bool {
        self.reader.session.is_read() && self.reader.session.to_look_up() <= SHORT
    }

    /// Take in one answer, if there is any. More could keep a key waiting.
    pub(super) fn take_answer(&mut self) -> Result<bool> {
        let Some(service) = &mut self.service else {
            return Ok(false);
        };
        let Ok(news) = service.news.try_recv() else {
            return Ok(false);
        };
        service.open -= 1;
        match news {
            News::About(info) => {
                let build = self.about.as_ref().and_then(|about| about.build.as_deref());
                match info {
                    Ok(info) => service.meet(&info, build.unwrap_or_default()),
                    Err(failure) => service.fault = Some(message(&failure)),
                }
                if service.has.is_some() {
                    self.show_looked_up()?;
                }
            }
            News::Batch { id, took, items } => {
                service.batches -= 1;
                let pace = service.pace.map_or(took, |pace| (pace + took) / 2);
                match items
                    .map_err(|failure| message(&failure))
                    .and_then(answered)
                {
                    Ok(items) => {
                        service.pace = Some(pace);
                        if self.reader.session.receive_batch(id, items)? {
                            // Everything is looked up again, because the data are others now.
                            self.known.clear();
                            self.drawn.clear();
                            service.whole.clear();
                        }
                    }
                    Err(message) => self.reader.session.lose(id, Some(message), 0),
                }
            }
            News::Whole { name, found } => {
                let found = match *found {
                    Ok(BatchItem::Ok { result }) => Whole::Known(Box::new(result)),
                    Ok(BatchItem::Error { error, .. }) => {
                        let is_lost = error.is_service_fault() || error.is_row_fault();
                        Whole::Without(error.message, is_lost)
                    }
                    Err(failure) => Whole::Without(message(&failure), true),
                };
                service.whole.insert(name, found);
            }
        }
        Ok(true)
    }

    /// Have the columns that the service can fill.
    fn show_looked_up(&mut self) -> Result<()> {
        let has = self
            .service
            .as_ref()
            .and_then(|service| service.has.clone());
        let (Some(has), Some(words)) = (has, &self.words) else {
            return Ok(());
        };
        self.columns = words.columns(Some(&has));
        let names = read_columns(&has).map(str::to_owned);
        let mut columns = self.base.columns.take().unwrap_or_default();
        columns.extend(names);
        self.base.columns = Some(columns);
        self.base.has(has);
        self.drawn.clear();
        if let Err(fault) = self.ask(Action::Show) {
            // The service lacks what the filter or the sort asks for.
            self.question = Question::default().step(Action::Show, None)?;
            self.ask(Action::Show)?;
            if let Some(service) = &mut self.service {
                service.fault = Some(fault.message);
            }
        }
        Ok(())
    }

    /// Send what is needed next, as far as the service takes several requests at once.
    pub(super) fn send_more(&mut self) {
        while self.service.as_ref().is_some_and(Service::may_send) {
            let (is_short, is_saving) = (self.is_short(), self.is_saving());
            let Some(service) = &mut self.service else {
                return;
            };
            let may_start = is_saving || service.may_start.unwrap_or(is_short);
            let session = &mut self.reader.session;
            let screen = self.screen.clone();
            let next = session.next_for_screen(screen, may_start, service.most);
            let Some((id, request)) = next else { return };
            let ask = move |client: &Client| {
                let start = Instant::now();
                let count = request.variants.len();
                let client = client.for_one_request(count);
                let items = client.annotate_batch(request).collect();
                News::Batch {
                    id,
                    took: start.elapsed(),
                    items,
                }
            };
            if service.send(ask) {
                service.batches += 1;
            } else {
                session.lose(id, Some(NO_THREAD.to_owned()), 0);
            }
        }
    }

    /// A line of the table with its lookup.
    pub(super) fn shown(&self, line: usize) -> Option<Shown> {
        self.service.as_ref()?.has.as_ref()?;
        self.reader.session.shown_at(line)
    }

    /// The same as the table's words need it.
    pub(super) fn looked<'a>(&'a self, shown: &'a Shown) -> Looked<'a> {
        Looked {
            shown,
            header: self.reader.session.shown_header(),
            has_names: self.has_names(),
        }
    }

    fn has_names(&self) -> bool {
        let has = self
            .service
            .as_ref()
            .and_then(|service| service.has.as_ref());
        has.is_some_and(|has| has.combinations)
    }

    /// Whether somebody still wants answers, so that a gap is the service's doing.
    pub(super) fn is_asked(&self) -> bool {
        self.service
            .as_ref()
            .is_some_and(|service| !service.is_paused)
    }

    /// Whether the service answers, as far as anybody knows.
    pub(super) fn is_there(&self) -> bool {
        let faults = self.service.as_ref().map(|service| service.fault.is_some());
        self.is_asked() && faults == Some(false) && !self.reader.session.is_stopped()
    }

    /// Why nothing more comes, though somebody waits for it.
    pub(super) fn silence(&self) -> Option<String> {
        let service = self.service.as_ref()?;
        let is_silent = service.batches == 0 && self.reader.session.is_silent();
        let held = || self.reader.session.progress()?.held;
        let held =
            || held().map_or_else(|| "The service gave no answer.".into(), |one| one.message);
        service.fault.clone().or_else(|| is_silent.then(held))
    }

    /// Whether the service hasn't said yet what it has.
    pub(super) fn is_starting(&self) -> bool {
        self.is_there() && self.service.as_ref().is_some_and(|one| one.has.is_none())
    }

    /// Whether a value that isn't there yet is on its way.
    pub(super) fn is_coming(&self) -> bool {
        self.service.as_ref().is_some_and(|service| {
            let is_silent = service.batches == 0 && self.reader.session.is_silent();
            !service.is_paused && service.fault.is_none() && !is_silent
        })
    }

    /// Everything that the service says about one line of the table, counting from 0, with every
    /// transcript. The first call asks for it. None if nothing is looked up.
    pub fn record(&mut self, line: usize) -> Option<Record> {
        let shown = self.shown(line)?;
        let looked = self.looked(&shown);
        let Some(name) = shown.name.clone() else {
            return Some(Record::without(looked.why()));
        };
        let says = looked.why_not();
        if says.is_some() && !looked.is_waiting() {
            return Some(Record::without(looked.why()));
        }
        // One variant that got no answer doesn't keep the others from their records.
        let is_open = self.is_coming() || says.is_none() && self.is_there();
        let without = match self.is_asked() {
            true => "No answer. l asks again.",
            false => "It isn’t looked up.",
        };
        let names = self.has_names();
        let service = self.service.as_ref()?;
        match service.whole.get(&name) {
            Some(Whole::Known(result)) => return Some(Record::new(result, &shown, names)),
            Some(Whole::Asked) => return Some(Record::waiting()),
            Some(Whole::Without(why, _)) => return Some(Record::without(why.clone())),
            None if !is_open => return Some(Record::without(without.to_owned())),
            None => {}
        }
        let service = self.service.as_mut()?;
        if service.may_send() {
            let has = service.has.as_ref()?;
            let mut fields = vec!["names", "clinvar", "clinvar.records.submissions"];
            fields.extend(has.gnomad.then_some("gnomad"));
            let request = BatchRequest::new([name.clone()])
                .assembly(&has.assembly)
                .transcripts(Transcripts::All)
                .fields(fields);
            let asked = name.clone();
            let ask = move |client: &Client| {
                let client = client.for_one_request(1);
                let found = client.annotate_batch(request).next();
                let found = found.unwrap_or_else(|| {
                    Err(Failure::local(
                        "invalid_response",
                        "The service sent no answer.",
                    ))
                });
                News::Whole {
                    name: asked,
                    found: Box::new(found),
                }
            };
            if service.send(ask) {
                service.whole.insert(name, Whole::Asked);
            }
        }
        Some(Record::waiting())
    }
}
