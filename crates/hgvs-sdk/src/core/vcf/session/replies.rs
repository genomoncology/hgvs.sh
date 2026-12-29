//! What the service said about each allele, and which alleles are on their way.

use super::super::super::{
    AnnotationBatchResponse, AnnotationResult, BatchItem, BatchRequest, ErrorEnvelope, Misfits,
    Problem, Transcripts, cells::without_update, limits,
};
use super::super::{COLUMNS, Outcome, on_build};
use super::hold::{Asked, Held, Hold, Silence};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
#[expect(
    clippy::disallowed_types,
    reason = "Caches the last unpacked reply pack across &self lookups of adjacent alleles"
)]
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};

/// The most room for replies, packed. Past it the oldest go, and may be asked for again.
const ROOM: usize = 64 << 20;
/// How many replies are packed together. Together they take about a tenth of their room, and to
/// read one is to unpack all.
const PACKED: usize = 64;
/// The replies to this many batches stay in any case, because a row can need several together.
const RECENT: u32 = 8;
/// How many replies in a row may come from a release that is gone, as when several servers are
/// being updated.
const MOST_STALE: usize = 20;
/// How often an allele is tried that the service can't answer for, while it answers for others.
const MOST_TRIES: u32 = 5;

/// Everything that a filter, a sort or a table can need, so that an allele is asked for once.
const PARTS: [&str; 2] = ["names", "clinvar"];
/// Asked for only when something needs it, because a service can lack it for a build.
pub(super) const GNOMAD: &str = "gnomad";
/// Asked for only when something reads it. A service can have the rest of gnomAD without it.
pub(super) const HEMIZYGOTES: &str = "gnomad.hemizygotes";

/// What to ask about an allele.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) transcripts: Transcripts,
    pub(super) without_names: bool,
    /// Also how common it is.
    pub(super) gnomad: bool,
    /// With the people who have a single X or Y.
    pub(super) hemizygotes: bool,
}

impl Wanted {
    /// The parts, and by name each value in them that something can read. A service that doesn't
    /// know a value leaves it out of its part, and refuses its name.
    fn fields(&self) -> Vec<String> {
        let mut fields = Vec::new();
        for part in PARTS.into_iter().chain(self.gnomad.then_some(GNOMAD)) {
            if self.without_names && part == "names" {
                continue;
            }
            fields.push(part.to_owned());
            for value in COLUMNS.iter().filter_map(|field| field.id.reply_field()) {
                let is_wanted = value != HEMIZYGOTES || self.hemizygotes;
                let is_inside = value.split('.').next() == Some(part);
                if is_inside && is_wanted && !fields.iter().any(|field| field == value) {
                    fields.push(value.to_owned());
                }
            }
        }
        fields
    }

    /// Whether a reply to `other` has all of it.
    pub(super) fn is_in(&self, other: &Self) -> bool {
        // A reply with every transcript has the canonical ones too.
        let has_transcripts = self.transcripts == other.transcripts
            || (self.transcripts == Transcripts::Canonical
                && other.transcripts == Transcripts::All);
        has_transcripts
            && (self.without_names || !other.without_names)
            && (other.gnomad || !self.gnomad)
            && (other.hemizygotes || !self.hemizygotes)
    }
}

/// The release of each part of the data.
type Releases = BTreeMap<String, String>;

#[derive(Debug)]
enum Reply {
    /// It is on its way.
    Sent,
    /// It got no answer, and is asked for again later.
    Held,
    /// The number of its pack, and its place there.
    Ok(u64, usize),
    Error(Problem),
}

/// The replies to one kind of request.
#[derive(Debug)]
struct Scope {
    wanted: Wanted,
    replies: BTreeMap<Box<str>, Reply>,
}

/// Alleles to send in one request.
#[derive(Debug)]
struct Batch {
    scope: usize,
    alleles: Vec<String>,
    /// The same as they are sent, each with the file's genome build unless it is in `unlabelled`.
    names: Vec<String>,
}

/// What the page got for a batch.
#[derive(Debug)]
pub struct Answered<'a> {
    pub status: u16,
    pub body: &'a str,
    /// How long the service asks to wait, in milliseconds.
    pub wait: Option<u64>,
}

/// Answers as JSON, one in each line.
#[derive(Debug)]
struct Pack {
    number: u64,
    batch: u32,
    scope: usize,
    alleles: Vec<Box<str>>,
    zipped: Vec<u8>,
}

/// What came of the reply to a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Received {
    /// It is kept with the others.
    Kept,
    /// The service has another release of its data. Everything before this reply is gone.
    Changed,
    /// This batch mixes releases or comes from one already discarded.
    Stale,
}

#[derive(Debug, Default)]
pub(super) struct Replies {
    scopes: Vec<Scope>,
    /// From the oldest on.
    packs: VecDeque<Pack>,
    /// How many packs there have been.
    packed: u64,
    /// The pack that was read last, because neighbours are often read together.
    #[expect(
        clippy::disallowed_types,
        reason = "Caches the last unpacked reply pack across &self lookups of adjacent alleles"
    )]
    unpacked: RefCell<Option<(u64, Vec<String>)>>,
    room: usize,
    /// Another limit than the usual one.
    limit: Option<usize>,
    /// How many packs went away because there was no room.
    dropped: u64,
    batches: BTreeMap<u32, Batch>,
    /// What the service refused with its genome build, and is asked without it. An older service can
    /// refuse a row for the build alone, and only then does it say whether the bases fit the other
    /// build.
    unlabelled: BTreeSet<Box<str>>,
    last: u32,
    /// The most to send at once, as far as is known.
    most: Option<usize>,
    releases: Option<Releases>,
    /// The releases before it.
    gone: Vec<Releases>,
    stale: usize,
    hold: Option<Hold>,
    /// One allele may have failed in several charts beside the same question.
    pub(super) failures: BTreeSet<Box<str>>,
    /// How often the service failed for one allele while it answered.
    tries: BTreeMap<Asked, u32>,
}

impl Replies {
    /// Keep fewer replies than usual, or more.
    pub(super) fn limit(&mut self, room: usize) {
        self.limit = Some(room);
    }

    /// This number changes when replies go away because there is no room for them.
    pub(super) fn dropped(&self) -> u64 {
        self.dropped
    }

    pub(super) fn has_answers(&self) -> bool {
        !self.packs.is_empty()
    }

    /// What came of an allele, or none if that isn't known yet.
    pub(super) fn get(&self, wanted: &Wanted, allele: &str) -> Option<Outcome> {
        let mut found = self.find(wanted, allele);
        found.find_map(|(scope, reply)| {
            let mut outcome = self.read(allele, reply)?;
            if let Outcome::Ok { result } = &mut outcome
                && scope.wanted.transcripts != wanted.transcripts
            {
                result.keep_canonical();
            }
            Some(outcome)
        })
    }

    fn read(&self, allele: &str, reply: &Reply) -> Option<Outcome> {
        Some(match reply {
            Reply::Sent | Reply::Held => return None,
            Reply::Ok(pack, place) => Outcome::Ok {
                result: Box::new(self.unpack(*pack, *place)?),
            },
            Reply::Error(error) => Outcome::Error {
                input: allele.to_owned(),
                error: error.clone(),
                more: serde_json::Map::new(),
            },
        })
    }

    fn unpack(&self, number: u64, place: usize) -> Option<AnnotationResult> {
        let mut unpacked = self.unpacked.borrow_mut();
        if unpacked.as_ref().is_none_or(|(known, _)| *known != number) {
            let first = self.packs.front()?.number;
            let pack = self
                .packs
                .get(usize::try_from(number.checked_sub(first)?).ok()?)?;
            let mut text = String::new();
            let mut reader = ZlibDecoder::new(pack.zipped.as_slice());
            reader.read_to_string(&mut text).ok()?;
            *unpacked = Some((number, text.lines().map(str::to_owned).collect()));
        }
        let (_, lines) = unpacked.as_ref()?;
        serde_json::from_str(lines.get(place)?).ok()
    }

    /// What is known of an allele from the replies that have all that is wanted. Those that have
    /// nothing else come first.
    fn find<'a>(
        &'a self,
        wanted: &'a Wanted,
        allele: &'a str,
    ) -> impl Iterator<Item = (&'a Scope, &'a Reply)> {
        let same = self.scopes.iter().filter(|scope| scope.wanted == *wanted);
        let is_wider = |scope: &&Scope| scope.wanted != *wanted && wanted.is_in(&scope.wanted);
        let wider = self.scopes.iter().filter(is_wider);
        same.chain(wider)
            .filter_map(|scope| Some((scope, scope.replies.get(allele)?)))
    }

    pub(super) fn has(&self, wanted: &Wanted, allele: &str) -> bool {
        let mut found = self.find(wanted, allele);
        found.any(|(_, reply)| matches!(reply, Reply::Ok(..) | Reply::Error(_)))
    }

    /// Why there is no answer for this allele, if that is all that will ever come.
    pub(super) fn error(&self, wanted: &Wanted, allele: &str) -> Option<&Problem> {
        let mut scopes = self.scopes.iter();
        scopes.find_map(|scope| {
            let found = scope
                .replies
                .get(allele)
                .filter(|_| wanted.is_in(&scope.wanted));
            match found? {
                Reply::Error(error) => Some(error),
                Reply::Sent | Reply::Held | Reply::Ok(..) => None,
            }
        })
    }

    /// How well the alleles that have an answer fit the genome build.
    pub(super) fn misfits(&self) -> Misfits {
        // Another question may have asked for the same allele.
        let mut answered = BTreeMap::new();
        for (allele, reply) in self.scopes.iter().flat_map(|scope| &scope.replies) {
            let refusal = match reply {
                Reply::Sent | Reply::Held => continue,
                Reply::Ok(..) => None,
                Reply::Error(error) => Some(error),
            };
            answered.insert(allele, refusal);
        }
        let mut rows = BTreeMap::<_, Vec<_>>::new();
        for (allele, refusal) in answered {
            let row = allele.rsplit_once('|').map(|(row, _)| row);
            rows.entry(row).or_default().push(refusal);
        }
        let mut misfits = Misfits::default();
        for refusals in rows.into_values() {
            misfits.see_row(refusals);
        }
        misfits
    }

    /// Whether nobody has asked about this allele yet.
    pub(super) fn is_new(&self, wanted: &Wanted, allele: &str) -> bool {
        self.find(wanted, allele).next().is_none()
    }

    /// Forget the failures, so that they are tried again. Says whether there were any.
    pub(super) fn forget_failures(&mut self) -> bool {
        self.tries.clear();
        if self.failures.is_empty() {
            return false;
        }
        self.failures.clear();
        for scope in &mut self.scopes {
            scope
                .replies
                .retain(|_, reply| !matches!(reply, Reply::Error(error) if error.is_row_fault()));
        }
        true
    }

    /// How many alleles to send at once, when the page wants up to `wanted`.
    pub(super) fn size(&self, wanted: Option<usize>) -> usize {
        let most = self.most.unwrap_or(usize::MAX);
        wanted.unwrap_or(limits::FIRST_BATCH).clamp(1, most)
    }

    /// Note that these are being sent. Returns the number of the batch and the request.
    pub(super) fn send(
        &mut self,
        assembly: &str,
        wanted: Wanted,
        alleles: Vec<String>,
    ) -> (u32, BatchRequest) {
        let names = alleles.iter().map(|allele| {
            if self.unlabelled.contains(allele.as_str()) {
                allele.clone()
            } else {
                on_build(allele, assembly)
            }
        });
        let names: Vec<_> = names.collect();
        let request = BatchRequest::new(names.clone())
            .assembly(assembly)
            .transcripts(wanted.transcripts.clone())
            .fields(wanted.fields());
        let known = |scope: &Scope| scope.wanted == wanted;
        let scope = self.scopes.iter().position(known);
        let scope = scope.unwrap_or_else(|| {
            self.scopes.push(Scope {
                wanted,
                replies: BTreeMap::new(),
            });
            self.scopes.len() - 1
        });
        for allele in &alleles {
            self.set(scope, allele, Reply::Sent);
        }
        self.last += 1;
        self.batches.insert(
            self.last,
            Batch {
                scope,
                alleles,
                names,
            },
        );
        (self.last, request)
    }

    fn set(&mut self, scope: usize, allele: &str, reply: Reply) {
        if let Some(scope) = self.scopes.get_mut(scope) {
            if matches!(&reply, Reply::Error(error) if error.is_row_fault()) {
                self.failures.insert(allele.into());
            }
            scope.replies.insert(allele.into(), reply);
        }
    }

    /// Take the reply to a batch. Without an answer in it, its alleles are asked for again later.
    pub(super) fn receive(
        &mut self,
        number: u32,
        assembly: &str,
        answered: &Answered<'_>,
        now: u64,
    ) -> Received {
        let Some(batch) = self.batches.remove(&number) else {
            return Received::Kept;
        };
        self.clear_sent(&batch);
        let items = match self.items(&batch, assembly, answered) {
            Ok(Some(items)) => items,
            // The alleles come back in smaller batches, or never.
            Ok(None) => return Received::Kept,
            Err(message) => {
                self.hold(number, &batch, message, answered.wait, now);
                return Received::Kept;
            }
        };
        self.accept(number, &batch, items, Some(answered), now)
    }

    fn clear_sent(&mut self, batch: &Batch) {
        if let Some(scope) = self.scopes.get_mut(batch.scope) {
            for allele in &batch.alleles {
                scope.replies.remove(allele.as_str());
            }
        }
    }

    native_only! {
        /// The queue returns outcomes in input order. A reply can span batches
        /// or finish only a prefix. Keep the remaining alleles in flight.
        pub(super) fn receive_next(
            &mut self,
            items: &mut std::vec::IntoIter<BatchItem<AnnotationResult>>,
            now: u64,
        ) -> Option<Received> {
            let (number, mut batch) = self.batches.pop_first()?;
            let part = items.by_ref().take(batch.names.len()).collect::<Vec<_>>();
            if part.len() < batch.names.len() {
                self.batches.insert(number, Batch {
                    scope: batch.scope,
                    alleles: batch.alleles.split_off(part.len()),
                    names: batch.names.split_off(part.len()),
                });
            }
            self.clear_sent(&batch);
            Some(self.accept(number, &batch, part, None, now))
        }

        /// The outcomes of one whole batch, which the client has checked.
        pub(super) fn receive_items(
            &mut self,
            number: u32,
            items: Vec<BatchItem<AnnotationResult>>,
        ) -> Received {
            let Some(batch) = self.batches.remove(&number) else {
                return Received::Kept;
            };
            self.clear_sent(&batch);
            self.accept(number, &batch, items, None, 0)
        }

        pub(super) fn lose_pending(&mut self, message: &str, now: u64) {
            while let Some((&id, _)) = self.batches.first_key_value() {
                self.lose(id, Some(message.to_owned()), now);
            }
        }
    }

    fn accept(
        &mut self,
        number: u32,
        batch: &Batch,
        items: Vec<BatchItem<AnnotationResult>>,
        browser: Option<&Answered<'_>>,
        now: u64,
    ) -> Received {
        let mut received = Received::Kept;
        match self.check_releases(&items) {
            Some(changed) if changed => {
                self.drop_all();
                received = Received::Changed;
            }
            Some(_) => self.stale = 0,
            None => {
                if self.stale < MOST_STALE {
                    self.stale += 1;
                } else {
                    let message = "The service is changing its data.".to_owned();
                    self.hold(number, batch, message, browser.and_then(|r| r.wait), now);
                }
                return Received::Stale;
            }
        }
        self.keep(number, batch, items, browser.is_some(), now);
        received
    }

    /// The answers in a reply. None if the batch held too much. The error is why there are none.
    fn items(
        &mut self,
        batch: &Batch,
        assembly: &str,
        answered: &Answered<'_>,
    ) -> Result<Option<Vec<BatchItem<AnnotationResult>>>, String> {
        let (status, body) = (answered.status, answered.body);
        let wanted = self.scopes.get(batch.scope).map(|scope| &scope.wanted);
        if status != 200 {
            let error = serde_json::from_str::<ErrorEnvelope>(body)
                .map_or_else(|_| no_reply(status), |envelope| envelope.error);
            let smaller = limits::smaller(Some(status), &error, batch.alleles.len());
            self.most = smaller.or(self.most);
            if smaller.is_some() {
                return Ok(None);
            }
            // One allele whose answer is too large for the service is refused, like any other.
            if let [allele] = batch.alleles.as_slice()
                && limits::smaller(Some(status), &error, 2).is_some()
            {
                self.set(batch.scope, allele, Reply::Error(error));
                return Ok(None);
            }
            // The service's own message names no source.
            if error.code == "source_unavailable" && wanted.is_some_and(|wanted| wanted.gnomad) {
                return Err(format!(
                    "The service has no gnomAD frequencies for {assembly}."
                ));
            }
            return Err(match status {
                429 => "The service is busy.".to_owned(),
                500.. => "The service isn't working right now.".to_owned(),
                _ => error.message,
            });
        }
        let reply = crate::core::decode_answer::<AnnotationBatchResponse>(body.as_bytes()).ok();
        let reply = reply.zip(wanted).and_then(|(mut reply, wanted)| {
            let (transcripts, fields) = (&wanted.transcripts, wanted.fields());
            reply
                .matches(&batch.names, assembly, transcripts, &fields)
                .then_some(reply)
        });
        let Some(reply) = reply else {
            return Err("The service sent an answer that this page can't read.".to_owned());
        };
        Ok(Some(reply.into_items()))
    }

    /// Whether these answers are the first from another release. None if they come from one that
    /// is gone, or from several.
    fn check_releases(&mut self, items: &[BatchItem<AnnotationResult>]) -> Option<bool> {
        let mut found: Option<&Releases> = None;
        for item in items {
            if let BatchItem::Ok { result } = item
                && *found.get_or_insert(&result.releases) != &result.releases
            {
                return None;
            }
        }
        let Some(found) = found else {
            return Some(false);
        };
        if let Some(releases) = self.releases.as_mut().filter(|known| agree(known, found)) {
            releases.extend(found.clone());
            return Some(false);
        }
        if self.gone.iter().any(|gone| agree(gone, found)) {
            return None;
        }
        let before = self.releases.replace(found.clone());
        let changed = before.is_some();
        self.gone.extend(before);
        Some(changed)
    }

    /// The release of ClinVar that the replies come from.
    pub(super) fn clinvar_release(&self) -> Option<&str> {
        self.releases.as_ref()?.get("clinvar").map(String::as_str)
    }

    /// Whether the data on the service changed since the first reply.
    pub(super) fn has_changed(&self) -> bool {
        !self.gone.is_empty()
    }

    fn drop_all(&mut self) {
        for scope in &mut self.scopes {
            scope
                .replies
                .retain(|_, reply| matches!(reply, Reply::Sent));
        }
        self.failures.clear();
        self.packs.clear();
        self.unpacked.take();
        self.room = 0;
        self.hold = None;
        self.tries.clear();
    }

    fn keep(
        &mut self,
        number: u32,
        batch: &Batch,
        items: Vec<BatchItem<AnnotationResult>>,
        split: bool,
        now: u64,
    ) {
        // Native queues already retried refused items according to client settings.
        let smaller = if split {
            let refused = items
                .iter()
                .filter(|item| limits::had_no_room(item))
                .count();
            limits::after_refusals(batch.alleles.len(), refused)
        } else {
            None
        };
        self.most = smaller.or(self.most);
        let mut answers = Vec::new();
        let (mut known, mut silent) = (Vec::new(), Vec::new());
        let asked = batch.alleles.iter().zip(&batch.names);
        for ((allele, name), item) in asked.zip(items) {
            if smaller.is_some() && limits::had_no_room(&item) {
                continue;
            }
            let asked = (batch.scope, allele.as_str().into());
            if let BatchItem::Error { error, .. } = &item
                && error.is_service_fault()
            {
                let tries = self.tries.entry(asked.clone()).or_default();
                *tries += 1;
                if *tries < MOST_TRIES {
                    silent.push(asked);
                    continue;
                }
            }
            known.push(asked);
            match item {
                BatchItem::Ok { mut result } => {
                    result.answer_row(allele);
                    let text = serde_json::to_string(&result).ok();
                    answers.extend(text.map(|text| (allele, text)));
                }
                BatchItem::Error { error, .. } if name != allele && !error.is_row_fault() => {
                    self.unlabelled.insert(allele.as_str().into());
                }
                BatchItem::Error { mut error, .. } => {
                    error.message = without_update(&error.message).to_owned();
                    self.set(batch.scope, allele, Reply::Error(error));
                }
            }
        }
        for answers in answers.chunks(PACKED) {
            self.pack(number, batch.scope, answers);
        }
        if let Some(hold) = &mut self.hold
            && hold.answered(number, &known)
        {
            self.let_go();
        }
        if !silent.is_empty() {
            let silence = Silence {
                message: "The service has no answer for some variants yet.".to_owned(),
                wait: None,
                stops_all: known.is_empty(),
            };
            self.add_to_hold(number, silent, silence, now);
        }
    }

    fn pack(&mut self, batch: u32, scope: usize, answers: &[(&String, String)]) {
        let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
        for (_, text) in answers {
            // Writing to memory can't fail.
            drop(writeln!(writer, "{text}"));
        }
        let Ok(mut zipped) = writer.finish() else {
            return;
        };
        zipped.shrink_to_fit();
        let number = self.packed;
        self.packed += 1;
        for (place, (allele, _)) in answers.iter().enumerate() {
            self.set(scope, allele, Reply::Ok(number, place));
        }
        self.room += zipped.len();
        let alleles = answers.iter().map(|(allele, _)| allele.as_str().into());
        self.packs.push_back(Pack {
            number,
            batch,
            scope,
            alleles: alleles.collect(),
            zipped,
        });
        let is_old = |pack: &mut Pack| pack.batch.saturating_add(RECENT) <= batch;
        while self.room > self.limit.unwrap_or(ROOM)
            && let Some(oldest) = self.packs.pop_front_if(is_old)
        {
            self.room -= oldest.zipped.len();
            self.dropped += 1;
            if let Some(scope) = self.scopes.get_mut(oldest.scope) {
                for allele in &oldest.alleles {
                    if matches!(scope.replies.get(allele), Some(Reply::Ok(pack, _)) if *pack == oldest.number)
                    {
                        scope.replies.remove(allele);
                    }
                }
            }
        }
    }

    /// No reply came.
    pub(super) fn lose(&mut self, number: u32, message: Option<String>, now: u64) {
        if let Some(batch) = self.batches.remove(&number) {
            let message = message.unwrap_or_else(|| "The service can't be reached.".to_owned());
            self.hold(number, &batch, message, None, now);
        }
    }

    /// No allele of this batch got an answer.
    fn hold(&mut self, number: u32, batch: &Batch, message: String, wait: Option<u64>, now: u64) {
        let alleles = batch.alleles.iter();
        let alleles = alleles.map(|allele| (batch.scope, allele.as_str().into()));
        let silence = Silence {
            message,
            wait,
            stops_all: true,
        };
        self.add_to_hold(number, alleles.collect(), silence, now);
    }

    fn add_to_hold(&mut self, number: u32, alleles: Vec<Asked>, silence: Silence, now: u64) {
        let hold = self.hold.get_or_insert_default();
        hold.add(number, self.last, alleles.clone(), silence, now);
        let is_over = hold.is_over();
        for (scope, allele) in alleles {
            let Some(scope) = self.scopes.get_mut(scope) else {
                continue;
            };
            if is_over {
                scope.replies.remove(&allele);
            } else {
                scope.replies.insert(allele, Reply::Held);
            }
        }
    }

    /// Ask again for what got no answer, if its time has come. Without a time, at once. Says
    /// whether there was something.
    pub(super) fn try_again(&mut self, now: Option<u64>) -> bool {
        let ended = self.hold.as_mut().and_then(|hold| hold.end(now));
        let Some(alleles) = ended else {
            return false;
        };
        release(&mut self.scopes, alleles);
        true
    }

    /// The service answers again.
    fn let_go(&mut self) {
        if let Some(hold) = self.hold.take() {
            release(&mut self.scopes, hold.alleles());
        }
    }

    /// Nothing is left to send. What got no answer before may not be wanted any more.
    pub(super) fn rest(&mut self) {
        if self.batches.is_empty() {
            self.hold.take_if(|hold| hold.is_over());
        }
    }

    /// Whether nothing may be sent now.
    pub(super) fn is_stopped(&self) -> bool {
        self.hold.as_ref().is_some_and(Hold::stops_all)
    }

    /// `waiting` is how many alleles the filter and the sort still need.
    pub(super) fn held(&self, waiting: usize) -> Option<Held> {
        self.hold.as_ref().map(|hold| hold.told(waiting))
    }
}

/// Whether the parts that both name have the same release. Not every reply has every part.
fn agree(one: &Releases, other: &Releases) -> bool {
    let differs =
        |(part, release): (&String, &String)| other.get(part).is_some_and(|other| other != release);
    !one.iter().any(differs)
}

fn release(scopes: &mut [Scope], alleles: &BTreeSet<Asked>) {
    for (scope, allele) in alleles {
        if let Some(scope) = scopes.get_mut(*scope)
            && matches!(scope.replies.get(allele), Some(Reply::Held))
        {
            scope.replies.remove(allele);
        }
    }
}

fn no_reply(status: u16) -> Problem {
    let message = format!("The service answered with the status {status}.");
    ErrorEnvelope::new("service_unavailable", &message).error
}
