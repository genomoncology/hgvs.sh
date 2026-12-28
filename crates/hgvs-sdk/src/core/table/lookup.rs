//! What to ask the service, in which order, and what it said.
//!
//! Nothing here opens a connection. The next questions follow from what isn't known yet, so a
//! lookup that failed, or one with another choice, goes on where it is and asks nothing twice.

#[cfg(feature = "excel")]
use super::super::{BatchRequest, SearchBatchRequest};
use super::{
    super::{
        AnnotationResult, BatchItem, SearchResult, ServiceInfo, Transcripts,
        other_build::other_than,
    },
    answer::{Others, doubtful, fits, gene_of, on_others},
    genes::is_gene,
    questions::{Questions, each_once},
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const GNOMAD: &str = "gnomad";

/// What the service has for a genome build.
#[derive(Clone, Debug, Default)]
pub(super) struct Offer {
    /// The releases of its data.
    pub(super) releases: BTreeMap<String, String>,
    pub(super) has_gnomad: bool,
}

/// What it said about a genome build, by what was asked.
#[derive(Debug, Default)]
pub(super) struct Known {
    /// The outcome of each name.
    pub(super) names: BTreeMap<String, BatchItem<SearchResult>>,
    /// gnomAD's counts for each place on the genome.
    pub(super) frequencies: BTreeMap<String, BatchItem<AnnotationResult>>,
    /// The names on all transcripts at a place.
    pub(super) transcripts: BTreeMap<String, BatchItem<AnnotationResult>>,
    /// All transcripts of a gene, or none if the service doesn't list it.
    pub(super) genes: BTreeMap<String, Option<Vec<String>>>,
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

/// What the service says about the transcripts of a gene, at `/gene/`.
#[derive(Debug, Deserialize)]
pub struct GeneReply {
    assembly: String,
    transcripts: Vec<GeneTranscript>,
}

#[derive(Debug, Deserialize)]
struct GeneTranscript {
    transcript: String,
}

impl GeneReply {
    /// Whether it is about this genome build.
    pub fn is_on(&self, assembly: &str) -> bool {
        self.assembly == assembly
    }

    /// The accession of each transcript.
    pub fn into_accessions(self) -> Vec<String> {
        let transcripts = self.transcripts.into_iter();
        transcripts.map(|row| row.transcript).collect()
    }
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
    /// Where only the protein change confirms an answer: all names at that place.
    Transcripts,
    /// All transcripts of the genes of those answers.
    Genes,
    /// The same names on those other transcripts, where they can mean another place.
    OtherTranscripts,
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
    /// Names, places or genes. There are none if the question is what the service has.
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
            .transcripts(self.transcripts())
            .fields(self.fields())
    }

    /// Which transcripts to ask for with a place.
    pub fn transcripts(&self) -> Transcripts {
        match self.stage {
            Stage::Transcripts => Transcripts::All,
            _ => Transcripts::Canonical,
        }
    }

    /// Which part of an answer to ask for with a place.
    pub fn fields(&self) -> Vec<String> {
        let field = match self.stage {
            Stage::Transcripts => "names",
            _ => GNOMAD,
        };
        vec![field.to_owned()]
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
        self.known(assembly).names.insert(name, item);
    }

    /// Note what came of a place, asked for `stage`.
    pub fn placed(
        &mut self,
        stage: Stage,
        assembly: &str,
        place: String,
        item: BatchItem<AnnotationResult>,
    ) {
        let known = self.known(assembly);
        let places = match stage {
            Stage::Transcripts => &mut known.transcripts,
            _ => &mut known.frequencies,
        };
        places.insert(place, item);
    }

    /// Note the transcripts of a gene, or that the service doesn't list it.
    pub fn listed(&mut self, assembly: &str, gene: String, transcripts: Option<Vec<String>>) {
        self.known(assembly).genes.insert(gene, transcripts);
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

    /// Forget where the service failed, so that it is asked again. Returns whether it had.
    pub fn forget_faults(&mut self) -> bool {
        fn drop<T>(items: &mut BTreeMap<String, BatchItem<T>>) -> bool {
            let before = items.len();
            items.retain(|_, item| !failed(item));
            items.len() < before
        }
        let mut had = false;
        for known in self.known.values_mut() {
            had |= drop(&mut known.names);
            had |= drop(&mut known.frequencies);
            had |= drop(&mut known.transcripts);
        }
        had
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
            retry: false,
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
    retry: bool,
}

impl<'r> View<'r> {
    pub(super) fn name(&self, name: &str) -> Option<&'r BatchItem<SearchResult>> {
        self.here?
            .names
            .get(name)
            .filter(|item| !self.retry || !failed(item))
    }

    /// The outcome of a name on the other genome build.
    pub(super) fn there(&self, name: &str) -> Option<&'r BatchItem<SearchResult>> {
        self.there?
            .names
            .get(name)
            .filter(|item| !self.retry || !failed(item))
    }

    pub(super) fn frequency(&self, place: &str) -> Option<&'r BatchItem<AnnotationResult>> {
        self.here?
            .frequencies
            .get(place)
            .filter(|item| !self.retry || !failed(item))
    }

    pub(super) fn transcripts(&self, place: &str) -> Option<&'r BatchItem<AnnotationResult>> {
        self.here?
            .transcripts
            .get(place)
            .filter(|item| !self.retry || !failed(item))
    }

    pub(super) fn gene(&self, gene: &str) -> Option<Option<&'r Vec<String>>> {
        Some(self.here?.genes.get(gene)?.as_ref())
    }

    pub(super) fn has_gnomad(&self) -> bool {
        self.offer.is_some_and(|offer| offer.has_gnomad)
    }

    /// The names whose answer only the protein change confirms.
    fn doubtful<'n>(
        &'n self,
        names: &'n [String],
    ) -> impl Iterator<Item = (&'n str, &'r SearchResult)> {
        names.iter().filter_map(|name| match self.name(name)? {
            BatchItem::Ok { result } => doubtful(name, result).map(|_| (name.as_str(), result)),
            BatchItem::Error { .. } => None,
        })
    }

    /// Whether a name of a place could be from the other build. `is_said` tells whether anything
    /// names the build of the table.
    pub(super) fn can_be_other(&self, name: &str, is_said: bool) -> bool {
        let fits = fits(self.name(name));
        self.has_other && (fits == Some(false) || fits == Some(true) && !is_said)
    }

    /// What isn't known yet of a stage, for these names. All but the names themselves are sorted.
    fn open(&self, questions: &Questions, names: &[String], stage: Stage) -> Vec<String> {
        let texts: BTreeSet<String> = match stage {
            Stage::Service => return Vec::new(),
            Stage::Names => {
                let is_open = |name: &&String| self.name(name).is_none();
                return names.iter().filter(is_open).cloned().collect();
            }
            Stage::Frequencies => {
                let names = names.iter().filter(|_| self.has_gnomad());
                let places = names.filter_map(|name| match self.name(name)? {
                    BatchItem::Ok { result } => result.hgvs_g.as_ref(),
                    BatchItem::Error { .. } => None,
                });
                let is_open = |place: &&String| self.frequency(place).is_none();
                places.filter(is_open).cloned().collect()
            }
            Stage::Transcripts => {
                let places = self.doubtful(names);
                let places = places.filter_map(|(_, result)| result.hgvs_g.as_ref());
                let is_open = |place: &&String| self.transcripts(place).is_none();
                places.filter(is_open).cloned().collect()
            }
            Stage::Genes => {
                // As the table and as the service calls them.
                let genes = self.doubtful(names).flat_map(|(name, result)| {
                    let (sent, _, taken) = doubtful(name, result).unwrap_or_default();
                    [Some(sent), gene_of(result, taken)]
                });
                let is_open = |gene: &&str| is_gene(gene) && self.gene(gene).is_none();
                let genes = genes.flatten().filter(is_open);
                genes.map(str::to_owned).collect()
            }
            Stage::OtherTranscripts => {
                let names = self.doubtful(names);
                let names = names.flat_map(|(name, result)| match on_others(name, result, self) {
                    Others::Names(names) => names,
                    Others::NotListed | Others::Open => Vec::new(),
                });
                names.filter(|name| self.name(name).is_none()).collect()
            }
            Stage::OtherBuild => {
                let names = questions.names_with_bases(self.assembly);
                let names = names.filter(|(name, is_said)| {
                    self.can_be_other(name, *is_said) && self.there(name).is_none()
                });
                let mut names: BTreeSet<_> = names.map(|(name, _)| name.to_owned()).collect();
                let beside = questions.names_beside(self);
                names.extend(beside.filter(|name| self.there(name).is_none()));
                names
            }
        };
        texts.into_iter().collect()
    }
}

impl Questions {
    /// The other of the two genome builds that the service reads.
    pub fn other_build(assembly: &str) -> &'static str {
        other_than(assembly)
    }

    /// The names to ask for on a genome build.
    fn names_on(&self, build: &str) -> Vec<String> {
        each_once(self.changes_on(build))
    }

    /// The next questions, or none if everything is known. Those of a table depend on what was
    /// chosen for it, and on what the service said before.
    pub fn next(&self, replies: &Replies) -> Option<Need> {
        self.open(replies, false)
    }

    /// Whether nothing is left to ask, not even what the service failed on.
    pub fn is_done(&self, replies: &Replies) -> bool {
        self.changes().all(|one| one.name.is_none()) || self.open(replies, true).is_none()
    }

    fn open(&self, replies: &Replies, retry: bool) -> Option<Need> {
        let builds = self.builds();
        if replies.offers.is_none() {
            return Some(Need {
                infer_build: false,
                stage: Stage::Service,
                assembly: builds.first().copied().unwrap_or_default().to_owned(),
                texts: Vec::new(),
            });
        }
        let need = |build: &str, asked: &str, names: &[String], stage: Stage| {
            let mut view = replies.on(build);
            view.retry = retry;
            let mut texts = view.open(self, names, stage);
            let mut infer_build = false;
            if stage == Stage::Names && !texts.is_empty() {
                // A heading or choice still counts, even when it says GRCh38.
                let implicit: BTreeSet<_> = self
                    .tables
                    .iter()
                    .filter(|table| {
                        table.build == build && !table.configured && !table.is_build_said
                    })
                    .flat_map(|table| self.changes_in(table.from..table.end))
                    .filter(|one| one.build.is_none())
                    .filter_map(|one| one.name.as_ref())
                    .collect();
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
        let in_turn = [
            Stage::Names,
            Stage::Frequencies,
            Stage::Transcripts,
            Stage::Genes,
            Stage::OtherTranscripts,
        ];
        let mut own = builds.iter().map(|build| (*build, self.names_on(build)));
        let own = own.find_map(|(build, names)| {
            let mut stages = in_turn.into_iter();
            stages.find_map(|stage| need(build, build, &names, stage))
        });
        own.or_else(|| {
            let mut builds = builds.iter();
            builds.find_map(|build| need(build, other_than(build), &[], Stage::OtherBuild))
        })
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
        for build in self.builds() {
            let mut view = replies.on(build);
            view.retry = retry;
            let names = self.names_on(build);
            for name in names.iter().filter(|name| view.name(name).is_none()) {
                told(build, name, false);
                all.texts += 1;
                let (reference, gene) = (name.split_once(':'), name.split_once(' '));
                match (reference, gene) {
                    _ if super::address(name).is_some() => all.places += 1,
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
                        let is_dna = change.starts_with("c.") || change.starts_with("n.");
                        if is_dna && change.contains(" p.") {
                            all.later.other_transcripts += 1;
                        }
                        // A protein change alone has no place.
                        if !is_dna {
                            continue;
                        }
                    }
                    _ => {}
                }
                if replies.has_frequencies(build) != Some(false) {
                    all.later.frequencies += 1;
                }
            }
            let known = |stage: Stage| view.open(self, &names, stage).len();
            all.later.frequencies += known(Stage::Frequencies);
            all.later.other_transcripts +=
                [Stage::Transcripts, Stage::Genes, Stage::OtherTranscripts]
                    .into_iter()
                    .map(known)
                    .max()
                    .unwrap_or_default();
            let is_open = |name: &str, is_said: bool| match view.name(name) {
                None => replies.offers.is_none() || view.has_other,
                Some(_) => view.can_be_other(name, is_said) && view.there(name).is_none(),
            };
            let others = self.names_with_bases(build);
            let others = others.filter(|(name, is_said)| is_open(name, *is_said));
            let mut others: BTreeSet<_> = others.map(|(name, _)| name.to_owned()).collect();
            others.extend(
                self.names_beside(&view)
                    .filter(|name| view.there(name).is_none()),
            );
            if replies.offers.is_none() || view.has_other {
                let asked = self.changes_on(build).filter(|asked| asked.has_places());
                let names = asked.filter_map(|asked| asked.name.as_ref());
                others.extend(names.filter(|name| view.name(name).is_none()).cloned());
            }
            all.later.other_build += others.len();
            others.iter().for_each(|name| told(view.other, name, true));
        }
        all.genes = genes.len();
        all.transcripts = transcripts.len();
        all
    }

    /// How many names of the tables have an answer, and how many there are.
    pub fn answered(&self, replies: &Replies) -> (usize, usize) {
        let (mut answered, mut all) = (0, 0);
        for build in self.builds() {
            let (view, names) = (replies.on(build), self.names_on(build));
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
    /// What can follow, which depends on the answers.
    pub later: Later,
}

/// What can follow the first questions, at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Later {
    /// Places to ask gnomAD about.
    pub frequencies: usize,
    /// Changes to ask for again on the other transcripts of their gene. How many texts that gives
    /// depends on how many transcripts the gene has.
    pub other_transcripts: usize,
    /// Variants to ask for on the other genome build.
    pub other_build: usize,
}

impl Later {
    /// The most texts that can follow, or none if that can't be known.
    pub fn at_most(&self) -> Option<usize> {
        (self.other_transcripts == 0).then_some(self.frequencies + self.other_build)
    }
}
