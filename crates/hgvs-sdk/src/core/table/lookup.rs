//! What to ask the service, in which order, and what it said.
//!
//! Nothing here opens a connection. The next questions follow from what isn't known yet, so a
//! lookup that failed, or one with another choice, goes on where it is and asks nothing twice.

#[cfg(feature = "excel")]
use super::super::{BatchRequest, SearchBatchRequest, Transcripts};
use super::{
    super::{
        AnnotationResult, BatchItem, SearchResult, ServiceInfo, asides::OTHER_BASES,
        other_build::other_than,
    },
    answer::fits,
    cut::take_numbers,
    questions::{Questions, each_once},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const GNOMAD: &str = "gnomad";

impl SearchResult {
    /// Ask and join by the service's full name when the place alone may lose a change.
    pub(super) fn frequency_key(&self) -> Option<&str> {
        let place = self.hgvs_g.as_deref()?;
        if let Some(read) = &self.read_as
            && !read.chose_default_transcript
            && let Some((transcript, _)) = read.name.split_once(':')
            && self.names.iter().flatten().any(|row| {
                row.transcript == transcript
                    && row
                        .note
                        .as_ref()
                        .is_some_and(|note| note.code == OTHER_BASES)
            })
        {
            return Some(&read.name);
        }
        Some(place)
    }
}

/// What the service has for a genome build.
#[derive(Clone, Debug, Default)]
pub(super) struct Offer {
    /// The releases of its data.
    pub(super) releases: BTreeMap<String, String>,
    pub(super) has_gnomad: bool,
    /// Whether it can tell that ClinVar has no record of a change.
    has_names: bool,
}

/// What it said about each text of one kind.
#[derive(Debug)]
struct Said<T> {
    items: BTreeMap<String, BatchItem<T>>,
    /// Those that it failed on and that are asked again. The failure stays until there is an answer.
    again: BTreeSet<String>,
}

impl<T> Default for Said<T> {
    fn default() -> Self {
        Self {
            items: BTreeMap::new(),
            again: BTreeSet::new(),
        }
    }
}

impl<T> Said<T> {
    fn note(&mut self, text: String, item: BatchItem<T>) {
        self.again.remove(&text);
        self.items.insert(text, item);
    }

    /// What is known about a text, unless it is asked again.
    fn find(&self, text: &str, again: Again) -> Option<&BatchItem<T>> {
        let is_open = |item: &&BatchItem<T>| match again {
            Again::None => false,
            Again::Marked => failed(item) && self.again.contains(text),
            Again::All => failed(item),
        };
        self.items.get(text).filter(|item| !is_open(item))
    }
}

/// What it said about a genome build.
#[derive(Debug, Default)]
struct Known {
    names: Said<SearchResult>,
    /// gnomAD's counts by the name or place sent to the service.
    frequencies: Said<AnnotationResult>,
}

/// Which failures count as open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Again {
    None,
    /// Those that somebody wants to ask again.
    Marked,
    All,
}

/// Who asks, and so how a note names what helps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asker {
    /// Somebody at a terminal, who has options.
    #[default]
    Command,
    /// Somebody at a web page, who chooses there.
    Page,
}

impl Asker {
    /// What to do about a genome build, at the start of a sentence or in it. `build` is a name or
    /// stands for one.
    pub(super) fn choose(self, build: &str, is_start: bool) -> String {
        match (self, is_start) {
            (Self::Command, true) => format!("Add --assembly {build}"),
            (Self::Command, false) => format!("add --assembly {build}"),
            (Self::Page, true) => format!("Choose {build} as its genome build"),
            (Self::Page, false) => format!("choose {build} as its genome build"),
        }
    }

    /// The same if we don't know which one.
    pub(super) fn choose_one(self) -> &'static str {
        match self {
            Self::Command => "Add --assembly with the build that the table is on.",
            Self::Page => "Choose the genome build that the table is on.",
        }
    }
}

/// Everything that the service said. It holds for other choices and for corrected rows too.
#[derive(Debug, Default)]
pub struct Replies {
    /// The day, such as 2026-12-22.
    pub day: String,
    /// Who asks.
    pub asker: Asker,
    /// What the service has for each genome build, once it said so.
    offers: Option<BTreeMap<String, Offer>>,
    known: BTreeMap<String, Known>,
    // An answer can name releases that /info omitted.
    seen: BTreeMap<String, BTreeMap<String, String>>,
}

/// A step of the lookup. A later one can need the answers of those before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// What the service has.
    Service,
    /// The names of the table.
    Names,
    /// How common the variants are.
    Frequencies,
    /// Names of places on a chromosome that can be from the other genome build, and of variants whose
    /// place in the table can be.
    OtherBuild,
}

/// The next questions.
#[derive(Clone, Debug)]
pub struct Need {
    /// Let the service read the build from these rows.
    pub infer_build: bool,
    /// What they are for.
    pub stage: Stage,
    /// The genome build to ask for.
    pub assembly: String,
    /// Names or places. There are none if the question is what the service has.
    pub texts: Vec<String>,
}

impl Need {
    #[cfg(feature = "excel")]
    pub(crate) fn search(&self) -> SearchBatchRequest {
        SearchBatchRequest::new(self.texts.clone())
            .assembly_if_named((!self.infer_build).then_some(self.assembly.as_str()))
    }

    #[cfg(feature = "excel")]
    pub(crate) fn annotation(&self) -> BatchRequest {
        BatchRequest::new(self.texts.clone())
            .assembly(&self.assembly)
            .transcripts(Transcripts::Canonical)
            .fields([GNOMAD])
    }
}

fn failed<T>(item: &BatchItem<T>) -> bool {
    matches!(item, BatchItem::Error { error, .. } if error.is_row_fault())
}

impl Replies {
    /// Nothing is known yet.
    pub fn new(day: String) -> Self {
        Self {
            day,
            ..Self::default()
        }
    }

    /// Nothing is known yet, and a page asks.
    pub fn for_page(day: String) -> Self {
        Self {
            asker: Asker::Page,
            ..Self::new(day)
        }
    }

    /// Note what the service has.
    pub fn hear(&mut self, info: &ServiceInfo) {
        let offers = info.assemblies.iter().map(|build| {
            let offer = Offer {
                releases: build.releases.clone(),
                has_gnomad: build.sources.iter().any(|source| source == GNOMAD),
                has_names: info.has_combinations(),
            };
            (build.name.clone(), offer)
        });
        self.offers = Some(offers.collect());
    }

    fn known(&mut self, assembly: &str) -> &mut Known {
        self.known.entry(assembly.to_owned()).or_default()
    }

    /// Note what came of a name.
    pub fn named(&mut self, assembly: &str, name: String, item: BatchItem<SearchResult>) {
        self.known(assembly).names.note(name, item);
    }

    /// Note what gnomAD has for the name or place asked about.
    pub fn placed(&mut self, assembly: &str, key: String, item: BatchItem<AnnotationResult>) {
        self.known(assembly).frequencies.note(key, item);
    }

    /// Check each part on its own build, including parts first seen in a prior batch.
    #[cfg(feature = "excel")]
    pub(crate) fn accepts(&mut self, assembly: &str, releases: &BTreeMap<String, String>) -> bool {
        let offered = self.offers.as_ref().and_then(|offers| offers.get(assembly));
        let seen = self.seen.entry(assembly.to_owned()).or_default();
        for (part, release) in releases {
            let known = offered
                .and_then(|offer| offer.releases.get(part))
                .or_else(|| seen.get(part));
            match known {
                Some(value) if value != release => return false,
                None => {
                    seen.insert(part.clone(), release.clone());
                }
                _ => {}
            }
        }
        true
    }

    /// Forget everything, because the service has other data now.
    pub fn forget_all(&mut self) {
        self.offers = None;
        self.known.clear();
        self.seen.clear();
    }

    /// Whether the service has frequencies for a genome build. It isn't known before it said so.
    pub fn has_frequencies(&self, assembly: &str) -> Option<bool> {
        let offers = self.offers.as_ref()?;
        Some(offers.get(assembly).is_some_and(|offer| offer.has_gnomad))
    }

    /// The releases that the service named for a genome build.
    pub fn releases(&self, assembly: &str) -> Option<&BTreeMap<String, String>> {
        let offer = self.offers.as_ref()?.get(assembly)?;
        Some(&offer.releases)
    }

    pub(super) fn on<'r>(&'r self, assembly: &'r str) -> View<'r> {
        self.view(assembly, Again::None)
    }

    fn view<'r>(&'r self, assembly: &'r str, again: Again) -> View<'r> {
        let other = other_than(assembly);
        let offers = self.offers.as_ref();
        View {
            assembly,
            other,
            offer: offers.and_then(|offers| offers.get(assembly)),
            has_other: offers.is_some_and(|offers| offers.contains_key(other)),
            here: self.known.get(assembly),
            there: self.known.get(other),
            day: &self.day,
            asker: self.asker,
            again,
        }
    }
}

/// What is known for the tables on one genome build.
#[derive(Clone, Copy, Debug)]
pub(super) struct View<'r> {
    pub(super) assembly: &'r str,
    pub(super) other: &'static str,
    pub(super) offer: Option<&'r Offer>,
    /// Whether the service has the other build too.
    pub(super) has_other: bool,
    here: Option<&'r Known>,
    there: Option<&'r Known>,
    pub(super) day: &'r str,
    pub(super) asker: Asker,
    again: Again,
}

impl<'r> View<'r> {
    pub(super) fn name(&self, name: &str) -> Option<&'r BatchItem<SearchResult>> {
        self.here?.names.find(name, self.again)
    }

    /// The outcome of a name on the other genome build.
    pub(super) fn there(&self, name: &str) -> Option<&'r BatchItem<SearchResult>> {
        self.there?.names.find(name, self.again)
    }

    pub(super) fn frequency(&self, key: &str) -> Option<&'r BatchItem<AnnotationResult>> {
        self.here?.frequencies.find(key, self.again)
    }

    pub(super) fn has_gnomad(&self) -> bool {
        self.offer.is_some_and(|offer| offer.has_gnomad)
    }

    pub(super) fn has_names(&self) -> bool {
        self.offer.is_some_and(|offer| offer.has_names)
    }

    /// Whether a name of a place could be from the other build. `is_said` tells whether anything
    /// names the build of the table.
    pub(super) fn can_be_other(&self, name: &str, is_said: bool) -> bool {
        let fits = fits(self.name(name));
        self.has_other && (fits == Some(false) || fits == Some(true) && !is_said)
    }

    fn pending<'a>(
        self,
        names: impl Iterator<Item = &'a String>,
    ) -> impl Iterator<Item = &'a String> {
        names.filter(move |name| self.name(name).is_none())
    }

    /// What isn't known yet of a stage, for these names. All but the names themselves are sorted.
    fn open(&self, questions: &Questions, names: &[&String], stage: Stage) -> Vec<String> {
        let texts: BTreeSet<String> = match stage {
            Stage::Service => return Vec::new(),
            Stage::Names => return self.pending(names.iter().copied()).cloned().collect(),
            Stage::Frequencies => {
                let names = names.iter().filter(|_| self.has_gnomad());
                let keys = names.filter_map(|name| match self.name(name)? {
                    BatchItem::Ok { result } => result.frequency_key(),
                    BatchItem::Error { .. } => None,
                });
                keys.filter(|key| self.frequency(key).is_none())
                    .map(str::to_owned)
                    .collect()
            }
            Stage::OtherBuild => {
                let names = questions.names_with_bases(self.assembly);
                let names = names.filter(|(name, is_said)| {
                    self.can_be_other(name, *is_said) && self.there(name).is_none()
                });
                let mut names: BTreeSet<_> = names.map(|(name, _)| name.to_owned()).collect();
                let beside = questions.names_beside(self).map(|(_, there)| there);
                let beside = beside.filter(|name| self.there(name).is_none());
                names.extend(beside.map(str::to_owned));
                names
            }
        };
        texts.into_iter().collect()
    }
}

/// The questions about the build of a table, each after the answers that it needs.
const IN_TURN: [Stage; 2] = [Stage::Names, Stage::Frequencies];

impl Questions {
    /// The other of the two genome builds that the service reads.
    pub fn other_build(assembly: &str) -> &'static str {
        other_than(assembly)
    }

    /// The names to ask for on a genome build.
    fn names_on(&self, build: &str) -> Vec<&String> {
        each_once(self.changes_on(build)).collect()
    }

    /// The next questions, or none if everything is known. Those of a table depend on what was
    /// chosen for it, and on what the service said before.
    pub fn next(&self, replies: &Replies) -> Option<Need> {
        self.open(replies, Again::Marked)
    }

    /// Whether nothing is left to ask, not even what the service failed on.
    pub fn is_done(&self, replies: &Replies) -> bool {
        !self.has_names() || self.open(replies, Again::All).is_none()
    }

    /// Whether anything in the tables can be asked for.
    pub(super) fn has_names(&self) -> bool {
        self.changes().any(|one| one.name.is_some())
    }

    /// Names sent first so the service can infer their build. A heading or choice
    /// still counts as explicit, even when it says GRCh38.
    fn implicit(&self, build: &str) -> BTreeSet<&String> {
        self.tables
            .iter()
            .filter(|table| table.build == build && !table.configured && !table.is_build_said)
            .flat_map(|table| self.changes_in(table.from..table.end))
            .filter(|one| one.build.is_none())
            .filter_map(|one| one.name.as_ref())
            .collect()
    }

    fn open(&self, replies: &Replies, again: Again) -> Option<Need> {
        let builds = self.builds();
        if replies.offers.is_none() {
            return Some(Need {
                infer_build: false,
                stage: Stage::Service,
                assembly: builds.first().copied().unwrap_or_default().to_owned(),
                texts: Vec::new(),
            });
        }
        let need = |build: &str, asked: &str, names: &[&String], stage: Stage| {
            let view = replies.view(build, again);
            let mut texts = view.open(self, names, stage);
            let mut infer_build = false;
            if stage == Stage::Names && !texts.is_empty() {
                let implicit = self.implicit(build);
                if texts.iter().any(|name| implicit.contains(name)) {
                    texts.retain(|name| implicit.contains(name));
                    infer_build = true;
                }
            }
            (!texts.is_empty()).then(|| Need {
                infer_build,
                stage,
                assembly: asked.to_owned(),
                texts,
            })
        };
        let mut own = builds.iter().map(|build| (*build, self.names_on(build)));
        let own = own.find_map(|(build, names)| {
            let mut stages = IN_TURN.into_iter();
            stages.find_map(|stage| need(build, build, &names, stage))
        });
        own.or_else(|| {
            let mut builds = builds.iter();
            builds.find_map(|build| need(build, other_than(build), &[], Stage::OtherBuild))
        })
    }

    /// Ask again for what the service failed on, of all that these questions need.
    pub fn retry(&self, replies: &mut Replies) {
        for build in self.builds() {
            let names = self.names_on(build);
            let open = |stage| replies.view(build, Again::All).open(self, &names, stage);
            let (own, keys) = (open(Stage::Names), open(Stage::Frequencies));
            let there = open(Stage::OtherBuild);
            replies.known(build).names.again.extend(own);
            replies.known(build).frequencies.again.extend(keys);
            replies.known(other_than(build)).names.again.extend(there);
        }
    }

    /// The same pending names as in the preview, in request order. Most tables
    /// only have one kind of build, so they need no index to put implicit names first.
    #[cfg(feature = "excel")]
    pub(super) fn pending(
        &self,
        replies: &Replies,
        mut start: usize,
        count: usize,
    ) -> Vec<super::session::plan::Pending<'_>> {
        let mut page = Vec::new();
        for assembly in self.builds() {
            let view = replies.view(assembly, Again::All);
            let names = || view.pending(each_once(self.changes_on(assembly)));
            let mixed =
                self.tables.len() > 1 || self.changes().any(|one| one.build == Some(assembly));
            let first = mixed.then(|| self.implicit(assembly));
            let inferred = |name: &&String| first.as_ref().is_some_and(|set| set.contains(*name));
            let before = first.iter().flat_map(|_| names().filter(inferred));
            for text in before.chain(names().filter(|name| !inferred(name))) {
                if start > 0 {
                    start -= 1;
                    continue;
                }
                page.push(super::session::plan::Pending { assembly, text });
                if page.len() == count {
                    return page;
                }
            }
        }
        page
    }

    /// What would be sent now, before anything is.
    pub fn to_send(&self, replies: &Replies) -> ToSend {
        self.preview(replies, false, |_, _, _| ())
    }

    /// Native annotation retries row faults automatically. Include those names in the
    /// preview without dropping their errors from the current rows and summary. `told` hears each
    /// genome build with a name to ask for on it, and whether that is only what can follow.
    pub(super) fn preview(
        &self,
        replies: &Replies,
        retry: bool,
        mut told: impl FnMut(&str, &str, bool),
    ) -> ToSend {
        let mut all = ToSend::default();
        let (mut genes, mut transcripts) = (BTreeSet::new(), BTreeSet::new());
        let mut numbers = BTreeSet::new();
        for build in self.builds() {
            let again = if retry { Again::All } else { Again::Marked };
            let view = replies.view(build, again);
            let names = self.names_on(build);
            for name in view.pending(names.iter().copied()) {
                told(build, name, false);
                all.texts += 1;
                let mut own = Vec::new();
                let change = take_numbers(name, &mut own);
                numbers.extend(own);
                let (reference, gene) = (name.split_once(':'), name.split_once(' '));
                match (reference, gene) {
                    _ if super::cut::star_name(&change).is_some() => all.star_names += 1,
                    _ if super::address(&change).is_some() => all.places += 1,
                    (Some((place, _)), _)
                        if place.starts_with("chr") || place.starts_with("NC_") =>
                    {
                        all.places += 1;
                    }
                    (Some((transcript, _)), _) if !transcript.contains(' ') => {
                        transcripts.insert(transcript.to_owned());
                        all.changes += 1;
                    }
                    (_, Some((gene, change))) => {
                        genes.insert(gene.to_owned());
                        all.changes += 1;
                        // A protein change alone has no place.
                        if !(change.starts_with("c.") || change.starts_with("n.")) {
                            continue;
                        }
                    }
                    _ => {}
                }
                if replies.has_frequencies(build) != Some(false) {
                    all.later.frequencies += 1;
                }
            }
            all.later.frequencies += view.open(self, &names, Stage::Frequencies).len();
            let is_open = |name: &str, is_said: bool| match view.name(name) {
                None => replies.offers.is_none() || view.has_other,
                Some(_) => view.can_be_other(name, is_said) && view.there(name).is_none(),
            };
            let others = self.names_with_bases(build);
            let others = others.filter(|(name, is_said)| is_open(name, *is_said));
            let mut others: BTreeSet<_> = others.map(|(name, _)| name.to_owned()).collect();
            let beside = self.names_beside(&view).map(|(_, there)| there);
            let beside = beside.filter(|name| view.there(name).is_none());
            others.extend(beside.map(str::to_owned));
            all.later.other_build += others.len();
            if replies.offers.is_none() || view.has_other {
                let asked = self.changes_on(build).filter(|asked| asked.has_places());
                let names = asked.filter_map(|asked| asked.name.as_ref());
                let names = names.filter(|name| view.name(name).is_none());
                let names: BTreeSet<_> = names.cloned().collect();
                // The answer can have another name for the variant, and then both are asked for.
                all.later.other_build += names.len();
                others.extend(names);
            }
            others.iter().for_each(|name| told(view.other, name, true));
        }
        all.genes = genes.len();
        all.transcripts = transcripts.len();
        all.numbers = numbers.len();
        all
    }

    /// How many names of the tables have an answer, and how many there are.
    pub fn answered(&self, replies: &Replies) -> (usize, usize) {
        let (mut answered, mut all) = (0, 0);
        for build in self.builds() {
            let (view, names) = (replies.view(build, Again::Marked), self.names_on(build));
            all += names.len();
            answered += names
                .iter()
                .filter(|name| view.name(name).is_some())
                .count();
        }
        (answered, all)
    }
}

/// How much would be sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToSend {
    /// Texts, each with one change.
    pub texts: usize,
    /// Different genes in them.
    pub genes: usize,
    /// Different transcripts in them.
    pub transcripts: usize,
    /// Texts with a change on a transcript or of a protein.
    pub changes: usize,
    /// Texts with a place on a chromosome.
    pub places: usize,
    /// Texts with a star name such as `CYP2C9*3`.
    pub star_names: usize,
    /// Different rs numbers in them, alone or beside a change.
    pub numbers: usize,
    /// What can follow, which depends on the answers.
    pub later: Later,
}

/// What can follow the first questions, at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Later {
    /// Places to ask gnomAD about.
    pub frequencies: usize,
    /// Variants to ask for on the other genome build.
    pub other_build: usize,
}

impl Later {
    /// The most texts that can follow.
    pub fn at_most(&self) -> usize {
        self.frequencies + self.other_build
    }
}
