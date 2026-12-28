//! The new cells of each row.

use super::super::{
    AlsoListed, BatchItem, Candidates, ClinVar, GnomadStatus, Misfits, Problem, ReadAs, SearchKind,
    SearchResult, TranscriptName, asides::OTHER_BASES, cells,
};
use super::{
    HEADINGS,
    beside::{self, AboutColumn},
    cut::whole,
    genes::is_gene,
    lookup::{Replies, View},
    note::{Note, Reason},
    questions::{Asked, Questions, Row, is_transcript},
    sheet::Sheet,
    verdict::{self, Verdict},
};
use std::collections::BTreeMap;

/// What a row says that was never asked about.
const NOT_ASKED: &str = "This one wasn't asked yet, so there is no answer. Check the table again.";
/// What it says if only a part was asked.
const PARTLY: &str =
    "Not everything about this row was asked yet, so another check can still change it.";
/// The status of the last row of a table that isn't finished.
const UNFINISHED: &str = "unfinished";
/// The frequency where gnomAD was asked and gave no answer.
const NOT_LOOKED_UP: &str = "couldn't be looked up";
/// The frequency where the service has no gnomAD for the genome build.
const NOT_AVAILABLE: &str = "not available";
/// The frequency where gnomAD wasn't asked yet.
const NOT_YET: &str = "not asked yet";
/// The most DNA changes that a note lists.
const LISTED: usize = 5;
/// How many rows came to what.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// Frequency coverage on the builds actually used by the rows.
    pub(super) frequencies: BTreeMap<String, bool>,
    /// Rows below the headings.
    pub rows_in: usize,
    /// The same, counted in the finished table.
    pub rows_out: usize,
    /// Rows with an answer that nothing speaks against.
    pub ok: usize,
    /// Rows with an answer that a person should look at.
    pub check: usize,
    /// Rows with a change that couldn't be read.
    pub not_read: usize,
    /// Rows that name no variant.
    pub without: usize,
    /// Rows that ClinVar puts into another group than the table does.
    pub differ: usize,
    /// Changes that the service failed on.
    pub faults: usize,
    /// Changes on a transcript that the service doesn't have on this build.
    pub no_transcript: usize,
    /// Rows about which not everything was asked.
    pub open: usize,
    /// The changes whose bases aren't the reference's.
    pub misfits: Misfits,
    /// What is so for whole columns.
    pub columns: Vec<AboutColumn>,
    /// The columns that rows were marked for.
    pub marks: beside::Marks,
}

/// The finished table.
#[derive(Clone)]
pub struct Finished {
    /// The file: every byte that was there, with the new cells behind each row.
    pub bytes: Vec<u8>,
    /// How many rows came to what.
    pub tally: Tally,
}

impl std::fmt::Debug for Finished {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Finished")
            .field("bytes", &self.bytes.len())
            .field("tally", &self.tally)
            .finish()
    }
}

/// What came of a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// It names no variant.
    #[default]
    NoVariant,
    /// It has an answer that nothing speaks against.
    Ok,
    /// It has an answer that a person should look at.
    Check,
    /// It has a change that couldn't be read or has no answer.
    NotRead,
}

impl Status {
    /// Each of them, in the order in which a person reads them.
    pub const ALL: [Self; 4] = [Self::Ok, Self::Check, Self::NotRead, Self::NoVariant];

    /// The word for it on a screen.
    pub fn name(self) -> &'static str {
        match self {
            Self::NoVariant => "Without a variant",
            Self::Ok => "OK",
            Self::Check => "To check",
            Self::NotRead => "Not read",
        }
    }

    /// The word for it in the table.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoVariant => "no_variant",
            Self::Ok => "ok",
            Self::Check => "check",
            Self::NotRead => "not_read",
        }
    }
}

/// The cells for one change.
#[derive(Default)]
struct Line {
    is_refused: bool,
    notes: Vec<Note>,
    read_as: String,
    gene: String,
    hgvs_c: String,
    hgvs_p: String,
    hgvs_g: String,
    address: String,
    clinvar: [String; 3],
    differs: Verdict,
    frequency: String,
    /// Whether the service failed on anything about it.
    has_failed: bool,
}

impl Line {
    fn check(&mut self, reason: Reason, text: impl Into<String>) {
        self.notes.push(Note::doubt(reason, text));
    }

    fn says(&mut self, reason: Reason, text: impl Into<String>) {
        self.notes.push(Note::says(reason, text));
    }

    /// Say what the service failed on.
    fn failed(&mut self, text: impl Into<String>) {
        self.has_failed = true;
        self.check(Reason::ServiceFailed, text);
    }

    fn refused(reason: Reason, text: impl Into<String>) -> Self {
        Self::without(Note::doubt(reason, text))
    }

    fn without(note: Note) -> Self {
        Self {
            is_refused: true,
            notes: vec![note],
            ..Self::default()
        }
    }

    fn status(&self) -> Status {
        if self.is_refused {
            Status::NotRead
        } else if self.notes.iter().any(|note| note.is_doubt) {
            Status::Check
        } else {
            Status::Ok
        }
    }

    fn cells(self) -> [String; 13] {
        let status = self.status().code();
        let notes: Vec<_> = self.notes.iter().map(|note| note.text.as_str()).collect();
        let notes = notes.join(" ");
        let [id, class, stars] = self.clinvar;
        [
            status.to_owned(),
            notes,
            self.read_as,
            self.gene,
            self.hgvs_c,
            self.hgvs_p,
            self.hgvs_g,
            id,
            class,
            stars,
            self.differs.text().to_owned(),
            self.frequency,
            self.address,
        ]
    }
}

/// Say how a transcript was chosen that the table doesn't name so. If it names another one, there is
/// an answer only if the protein change agrees, and a person should look at it.
fn choice(asked: &Asked, read: &ReadAs, line: &mut Line) -> Result<(), String> {
    let taken = read.name.split(':').next().unwrap_or_default();
    let base = |name: &str| name.split('.').next().map(str::to_owned);
    let is_named = asked.unused.iter().any(|name| base(name) == base(taken));
    let agrees = read.protein_agrees == Some(true) && read.protein_agrees_on.is_none();
    let named = match asked.unused.as_slice() {
        [] => "names no transcript".to_owned(),
        [name] if name.starts_with('N') && !name.contains('.') => {
            format!("names {name} without a version")
        }
        [name] => format!("names {name}, which can't be looked up"),
        names => format!("names several transcripts, {}", names.join(", ")),
    };
    match asked.unused.as_slice() {
        [_] if is_named && agrees => line.says(Reason::DefaultTranscript, format!(
            "The table {named}, and this is on {taken}, where the protein change agrees."
        )),
        [_] if is_named => line.check(Reason::DefaultTranscript, format!(
            "The table {named}, so this is on {taken}, and nothing confirms it."
        )),
        [] if agrees => line.says(Reason::DefaultTranscript, format!(
            "The table {named}, so this is on {taken}, the gene's default one, and the protein change agrees."
        )),
        [] => line.check(Reason::DefaultTranscript, format!(
            "The table {named}, so this is on {taken}, the gene's default one, and nothing confirms it."
        )),
        _ if is_named => line.check(Reason::DefaultTranscript, format!(
            "The table names several transcripts, and this is on one of them, {taken}, the gene's default one."
        )),
        // A gene that repeats itself can have both names twice, on two transcripts.
        _ if agrees => line.check(Reason::DefaultTranscript, format!(
            "The table {named}, so this is on {taken}, the gene's default one, and the protein change agrees. Another variant can have the same names there."
        )),
        _ => {
            return Err(format!(
                "The table {named}, and nothing confirms that {taken}, the gene's default one, gives the same variant."
            ));
        }
    }
    Ok(())
}

/// The answer on a gene's default transcript that only the protein change speaks for, with the
/// change and the transcript that was taken.
pub(super) fn doubtful<'a>(
    name: &'a str,
    result: &'a SearchResult,
) -> Option<(&'a str, &'a str, &'a str)> {
    let read = result.read_as.as_ref()?;
    let is_open = read.chose_default_transcript && read.protein_agrees == Some(true);
    let (gene, change) = name.split_once(' ')?;
    let taken = read.name.split(':').next().unwrap_or_default();
    (is_open && change.starts_with("c.")).then_some((gene, change, taken))
}

/// What the service calls the gene of a transcript.
pub(super) fn gene_of<'a>(result: &'a SearchResult, transcript: &str) -> Option<&'a str> {
    let mut names = result.names.iter().flatten();
    let found = names.find(|name| name.transcript == transcript)?;
    Some(&found.gene)
}

/// The same change on the other transcripts of its gene.
pub(super) enum Others {
    /// The names to ask for.
    Names(Vec<String>),
    /// The service doesn't list the gene's transcripts.
    NotListed,
    /// It wasn't asked yet.
    Open,
}

/// The same change on all other transcripts of the gene, where they may count in another way. Of
/// 2,660 names from another transcript of the gene, 123 agreed on the default one too, at another
/// place.
pub(super) fn on_others(name: &str, result: &SearchResult, answers: &View<'_>) -> Others {
    let Some((sent, change, taken)) = doubtful(name, result) else {
        return Others::Names(Vec::new());
    };
    let Some(own) = gene_of(result, taken).filter(|gene| is_gene(gene)) else {
        return Others::NotListed;
    };
    // An earlier name of the gene can still have transcripts of its own.
    let sent = if is_gene(sent) {
        answers.gene(sent)
    } else {
        Some(None)
    };
    let place = result.hgvs_g.as_deref();
    let item = place.map(|place| answers.transcripts(place));
    let (Some(listed), Some(sent), None | Some(Some(_))) = (answers.gene(own), sent, item) else {
        return Others::Open;
    };
    let Some(mut others) = listed.cloned() else {
        return Others::NotListed;
    };
    others.extend(sent.into_iter().flatten().cloned());
    let all = item.flatten().and_then(|item| match item {
        BatchItem::Ok { result } => result.names.as_deref(),
        BatchItem::Error { .. } => None,
    });
    let all = all.unwrap_or_default();
    let here = all.iter().filter(|other| other.gene == own);
    others.extend(here.map(|other| other.transcript.clone()));
    others.sort_unstable();
    others.dedup();
    // One that calls this very place the same way can't mean another.
    let short = change.split(' ').next();
    let is_same = |transcript: &String| {
        let mut names = all.iter().filter(|other| other.transcript == *transcript);
        names.any(|other| {
            let name = other.hgvs_c.as_deref();
            name.and_then(|name| name.split(':').nth(1)) == short
        })
    };
    others.retain(|other| other != taken && is_transcript(other) && !is_same(other));
    let names = others.into_iter();
    Others::Names(names.map(|other| format!("{other}:{change}")).collect())
}

/// Whether ClinVar has it, in a record of its own or in another. A name of it in the record of another
/// change says nothing.
fn is_known(result: &SearchResult) -> bool {
    result.clinvar.as_deref().is_some_and(|found| match found {
        ClinVar::Records { records, .. } => !records.is_empty(),
        ClinVar::Empty {
            only_together,
            as_haplotype,
            ..
        } => only_together.is_some() || as_haplotype.is_some(),
    })
}

/// Check that the same change on another transcript of the gene isn't another variant.
fn compare_others(name: &str, result: &SearchResult, answers: &View<'_>, line: &mut Line) {
    let others = match on_others(name, result, answers) {
        Others::Names(others) => others,
        Others::Open => return,
        Others::NotListed => {
            line.check(Reason::OtherTranscript, "The service lists no other transcripts of the gene, so nobody compared whether the same name fits another place on one of them.");
            return;
        }
    };
    if doubtful(name, result).is_some()
        && let Some(place) = result.hgvs_g.as_deref()
        && let Some(BatchItem::Error { error, .. }) = answers.transcripts(place)
    {
        // Those that the gene's list lacks are only known from here.
        if error.is_row_fault() {
            line.failed("The service failed on the transcripts at this place, so nobody compared whether the same name fits another place on one of them. Ask again.");
        } else {
            line.check(Reason::OtherTranscript, "The service doesn't say which transcripts are at this place, so nobody compared whether the same name fits another place on one of them.");
        }
        return;
    }
    for other in others {
        let transcript = other.split(':').next().unwrap_or_default();
        match answers.name(&other) {
            Some(BatchItem::Ok { result: found }) => {
                let agrees = found.read_as.as_ref().and_then(|read| read.protein_agrees);
                if agrees == Some(true) && found.hgvs_g != result.hgvs_g {
                    let known = match (is_known(result), is_known(found)) {
                        (true, false) => " ClinVar knows only the place in this row.",
                        (false, true) => " ClinVar knows only that other place.",
                        _ => "",
                    };
                    line.check(Reason::OtherTranscript, format!(
                        "On {transcript}, another transcript of the gene, the same name fits another place.{known} Look up which transcript the table counts on."
                    ));
                    return;
                }
            }
            Some(BatchItem::Error { error, .. }) if !error.is_row_fault() => {}
            None => {}
            _ => {
                line.failed(format!(
                    "The service failed on the same name on {transcript}, another transcript of the gene, so ask again."
                ));
                return;
            }
        }
    }
}

/// Which genome build the places in a table fit.
#[derive(Clone, Copy, Debug, Default)]
struct Builds {
    /// Changes with bases that fit the build asked for.
    here: usize,
    /// Those of them that don't fit the other one.
    only_here: usize,
    /// Changes with bases that fit only the other one.
    only_there: usize,
    /// Those that nobody has compared yet.
    open: usize,
}

/// Whether the bases of a name fit, if the answer says so.
pub(super) fn fits(item: Option<&BatchItem<SearchResult>>) -> Option<bool> {
    match item? {
        BatchItem::Ok { .. } => Some(true),
        BatchItem::Error { error, .. } => (error.code == "reference_mismatch").then_some(false),
    }
}

impl View<'_> {
    /// Whether the bases of a name fit here, and whether they fit the other build.
    fn fit(&self, name: &str) -> (Option<bool>, Option<bool>) {
        let item = self.name(name);
        let told = match item {
            Some(BatchItem::Error { error, .. }) if error.fits_assembly().is_some() => Some(true),
            _ => None,
        };
        (fits(item), told.or_else(|| fits(self.there(name))))
    }

    fn builds(&self, questions: &Questions) -> Builds {
        let mut names: Vec<_> = questions.names_with_bases(self.assembly).collect();
        names.sort_unstable();
        names.dedup_by_key(|(name, _)| *name);
        let mut builds = Builds::default();
        for (name, is_said) in names {
            let fit = self.fit(name);
            builds.here += usize::from(fit.0 == Some(true));
            builds.only_here += usize::from(fit == (Some(true), Some(false)));
            builds.only_there += usize::from(fit == (Some(false), Some(true)));
            let is_open = self.name(name).is_none()
                || self.can_be_other(name, is_said) && self.there(name).is_none();
            builds.open += usize::from(is_open);
        }
        builds
    }

    /// Whether something about a change wasn't asked yet that can change its answer.
    fn is_open(&self, asked: &Asked, builds: Builds) -> bool {
        let Some(name) = &asked.name else {
            return false;
        };
        let is_compared = match self.name(name) {
            None => false,
            Some(BatchItem::Error { .. }) => true,
            Some(BatchItem::Ok { result }) => {
                let place = result.hgvs_g.as_deref();
                let has_frequency =
                    !self.has_gnomad() || place.is_none_or(|place| self.frequency(place).is_some());
                has_frequency
                    && match on_others(name, result, self) {
                        Others::Names(others) => {
                            others.iter().all(|other| self.name(other).is_some())
                        }
                        Others::NotListed => true,
                        Others::Open => false,
                    }
            }
        };
        let is_own = self.fit(name) == (Some(true), Some(false));
        !is_compared || asked.on_genome.is_some() && builds.open > 0 && !is_own
    }

    fn data(&self) -> String {
        let releases = self.offer.into_iter().flat_map(|offer| &offer.releases);
        let releases = releases.map(|(source, release)| format!(", {source} {release}"));
        format!(
            "{}{}, asked {}",
            self.assembly,
            releases.collect::<String>(),
            self.day
        )
    }
}

/// Whether the service failed on a name when it was asked for on the other build.
fn has_failed_there(name: &str, answers: &View<'_>) -> bool {
    matches!(answers.there(name), Some(BatchItem::Error { error, .. }) if error.is_row_fault())
}

/// Say it if a place could be meant on the other build.
fn compare_builds(asked: &Asked, answers: &View<'_>, builds: Builds, line: &mut Line) {
    let (Some(place), Some(name)) = (asked.on_genome, &asked.name) else {
        return;
    };
    let other = answers.other;
    if place.has_bases && has_failed_there(name, answers) {
        line.failed(format!(
            "Whether it also fits {other} couldn't be looked up, so ask again."
        ));
    }
    let is_own = place.has_bases && answers.fit(name) == (Some(true), Some(false));
    let is_sure = if place.is_said {
        // A few odd rows don't speak against what somebody said.
        builds.only_there == 0 || builds.only_there < builds.here
    } else {
        builds.only_here > 0 && builds.only_there == 0
    };
    // As long as some aren't compared, nothing is sure, and the row says that instead.
    if is_own || is_sure || builds.open > 0 {
        return;
    }
    let against = match builds.only_there {
        0 => String::new(),
        1 => format!("another change in the table fits only {other}"),
        count => format!("{count} other changes in the table fit only {other}"),
    };
    let build = answers.assembly;
    line.check(Reason::Build, if place.is_said {
        format!("This was read on {build}, but {against}. Check which build the table is on.")
    } else {
        let and = if against.is_empty() { "" } else { ", and " };
        format!(
            "The place is there on both genome builds, and nothing confirms {build}{and}{against}. {}",
            answers.asker.choose_one()
        )
    });
}

/// The names of a variant on the transcript it was read on, or else on those of the gene.
fn names_for<'r>(result: &'r SearchResult, asked: &Asked) -> Vec<&'r TranscriptName> {
    let names = result.names.as_deref().unwrap_or_default();
    let read = result
        .read_as
        .as_ref()
        .and_then(|read| read.name.split(':').next());
    let on = |is: &dyn Fn(&TranscriptName) -> bool| {
        names.iter().filter(|name| is(name)).collect::<Vec<_>>()
    };
    let same = on(&|name| Some(name.transcript.as_str()) == read);
    if !same.is_empty() {
        return same;
    }
    let same = on(&|name| asked.gene.as_deref() == Some(name.gene.as_str()));
    if same.is_empty() {
        names.iter().collect()
    } else {
        same
    }
}

fn joined<'r>(
    names: &[&'r TranscriptName],
    text: impl Fn(&'r TranscriptName) -> Option<&'r str>,
) -> String {
    let mut texts: Vec<_> = names.iter().filter_map(|name| text(name)).collect();
    texts.dedup();
    texts.join("|")
}

/// Write how common the variant is, or why nobody knows.
fn write_frequency(answers: &View<'_>, line: &mut Line) {
    if !answers.has_gnomad() {
        // As long as nobody asked what the service has, nobody knows that either.
        line.frequency = answers.offer.map_or("", |_| NOT_AVAILABLE).to_owned();
        return;
    }
    let gnomad = match answers.frequency(&line.hgvs_g) {
        None if line.hgvs_g.is_empty() => {
            line.says(
                Reason::NotCompared,
                "It has no single place in the genome, so gnomAD wasn't asked.",
            );
            None
        }
        None => {
            NOT_YET.clone_into(&mut line.frequency);
            return;
        }
        Some(BatchItem::Ok { result }) => {
            if result.gnomad.is_none() {
                line.failed("The service's answer lacks gnomAD, so ask again.");
            }
            result.gnomad.as_deref()
        }
        Some(BatchItem::Error { error, .. }) if error.is_row_fault() => {
            line.failed("gnomAD couldn't be looked up, so ask again.");
            None
        }
        Some(BatchItem::Error { error, .. }) => {
            let text = format!("gnomAD couldn't be looked up. {}", cells::problem(error));
            line.check(Reason::Refused, text);
            None
        }
    };
    line.frequency = match gnomad.map(|gnomad| (gnomad.status, gnomad.frequency)) {
        None => NOT_LOOKED_UP.to_owned(),
        Some((GnomadStatus::Seen, Some(share))) => share.to_string(),
        Some((GnomadStatus::Seen, None)) => "seen".to_owned(),
        Some((GnomadStatus::Zero, _)) => "0".to_owned(),
        Some((GnomadStatus::NotSeen, _)) => "not seen".to_owned(),
        Some((GnomadStatus::NotCovered, _)) => "not covered".to_owned(),
    };
}

/// Name the other variants that ClinVar lists under what the table says. If the protein change
/// confirms today's variant, nobody has to look.
fn compare_listed(others: Option<&[AlsoListed]>, is_confirmed: bool, line: &mut Line) {
    for other in others.unwrap_or_default() {
        let protein = other.protein.as_ref();
        let protein = protein.map(|protein| format!(" ({protein})"));
        let said = format!(
            "ClinVar also lists {} as another name for {}{}",
            other.name,
            other.variant,
            protein.unwrap_or_default()
        );
        if is_confirmed {
            line.says(
                Reason::AnotherName,
                format!("{said}, but the table's protein change fits this one."),
            );
        } else {
            line.check(
                Reason::AnotherName,
                format!("{said}. Check which one the table means."),
            );
        }
    }
}

/// Say it if the answer isn't in the gene that the table names.
fn compare_gene(asked: &Asked, names: &[&TranscriptName], line: &mut Line) {
    if let Some(gene) = &asked.gene
        && names.is_empty()
        && !line.hgvs_g.starts_with("NC_012920")
    {
        line.check(
            Reason::OtherGene,
            format!("The table says {gene}, but no transcript that the service has lies there."),
        );
    }
    if let Some(gene) = &asked.gene
        && !names.is_empty()
        && !names
            .iter()
            .any(|name| name.gene.eq_ignore_ascii_case(gene))
    {
        let note = format!(
            "The table says {gene}, but this is in {}.",
            line.gene.replace('|', " and ")
        );
        line.check(Reason::OtherGene, note);
    }
}

/// Say where ClinVar has a variant without a record of its own, and on which
/// transcript the change gives the table's protein change, if not on the gene's default one.
fn say_elsewhere(result: &SearchResult, line: &mut Line) {
    if let Some(said) = result.says_protein_on().filter(|_| result.said().is_none()) {
        line.says(Reason::OtherProtein, format!("{said}."));
    }
    let release = result.releases.get("clinvar").map(String::as_str);
    let clinvar = result.clinvar.as_deref();
    if let Some(said) = clinvar.and_then(|found| found.elsewhere_in_full(release)) {
        line.says(Reason::NoOwnRecord, said);
    }
}

/// Say what else ClinVar lists under a name of the variant. If the row's own name is ClinVar's name for
/// another change, nobody can tell from here which of the two the table means. So a person has to look,
/// and ClinVar's classification of this one isn't compared with the table's.
fn say_listed_by_name(name: &str, clinvar: Option<&ClinVar>, line: &mut Line) {
    let Some(clinvar) = clinvar else { return };
    let mut said = clinvar.listed_in_full();
    let mut listed = clinvar.listed_by_name().iter();
    if listed.any(|one| one.is_another_change() && is_same_name(&one.name, name)) {
        said.push("Check which one the table means.".to_owned());
        line.check(Reason::AnotherName, said.join(" "));
        line.differs = Verdict::Nothing;
    } else if !said.is_empty() {
        line.says(Reason::AnotherName, said.join(" "));
    }
}

/// Whether two names are the same change on the same transcript, in any of its versions.
fn is_same_name(one: &str, other: &str) -> bool {
    let parts = |name: &str| {
        let (transcript, change) = name.split_once(':')?;
        let accession = transcript.split('.').next()?;
        Some((accession.to_owned(), change.to_owned()))
    };
    parts(one).is_some_and(|parts_of_one| parts(other) == Some(parts_of_one))
}

/// Say that the genome has other bases than the row's transcript: beside a name, or in place of one.
fn say_other_bases(names: &[&TranscriptName], line: &mut Line) {
    for name in names {
        let note = name.note.as_ref().map(|note| (&note.code, &note.message));
        let refusal = name
            .error
            .as_ref()
            .map(|error| (&error.code, &error.message));
        let found = [note, refusal].into_iter().flatten();
        for (_, message) in found.filter(|(code, _)| *code == OTHER_BASES) {
            line.says(Reason::OtherBases, message);
        }
    }
}

fn say_qualifications(clinvar: Option<&ClinVar>, names: &[&TranscriptName], line: &mut Line) {
    for note in clinvar.into_iter().flat_map(ClinVar::tumor_notes) {
        line.says(Reason::Qualification, note);
    }
    for name in names {
        for note in name.warnings() {
            line.says(
                Reason::Qualification,
                format!("{}: {note}", name.transcript),
            );
        }
    }
}

fn variant(asked: &Asked, result: &SearchResult, answers: &View<'_>, builds: Builds) -> Line {
    let names = names_for(result, asked);
    let clinvar = result.clinvar.as_deref();
    let place = result.hgvs_g.clone().unwrap_or_default();
    let mut line = Line {
        notes: asked.notes.clone(),
        gene: joined(&names, |name| Some(&name.gene)),
        hgvs_c: joined(&names, |name| name.hgvs_c.as_deref()),
        hgvs_p: joined(&names, |name| name.protein.as_ref()?.hgvs_p.as_deref()),
        clinvar: verdict::cells(clinvar),
        differs: verdict::compare(&asked.class, asked.shares_class, clinvar),
        hgvs_g: place,
        address: result.address.clone().unwrap_or_default(),
        ..Line::default()
    };
    write_frequency(answers, &mut line);
    say_qualifications(clinvar, &names, &mut line);
    let Some(read) = &result.read_as else {
        line.check(
            Reason::NewerService,
            "This service doesn't say how it read the name.",
        );
        return line;
    };
    line.read_as.clone_from(&read.name);
    if read.chose_default_transcript
        && let Err(reason) = choice(asked, read, &mut line)
    {
        return Line::refused(Reason::DefaultTranscript, reason);
    }
    if let Some(name) = &asked.name {
        compare_others(name, result, answers, &mut line);
    }
    compare_builds(asked, answers, builds, &mut line);
    compare_gene(asked, &names, &mut line);
    say_other_bases(&names, &mut line);
    let said = result.said();
    for said in said.iter().flatten() {
        line.says(Reason::AnotherName, *said);
    }
    if let Some(listed) = read.old_name.as_ref().filter(|_| said.is_none()) {
        line.says(
            Reason::AnotherName,
            format!("ClinVar lists {listed} as another name for this variant."),
        );
    }
    if let Some(today) = &read.by_todays_numbers {
        line.check(
            Reason::OldNumbers,
            format!("By today's numbers it would be {today}."),
        );
    }
    say_elsewhere(result, &mut line);
    say_listed_by_name(&read.name, clinvar, &mut line);
    let is_confirmed = read.protein_agrees == Some(true);
    compare_listed(read.also_listed.as_deref(), is_confirmed, &mut line);
    if let Some(other) = &read.also_fits {
        line.check(
            Reason::Build,
            format!("The place also fits {other}, so check the table's genome build."),
        );
    }
    if let Some(parts) = read.not_compared.as_ref().filter(|parts| !parts.is_empty()) {
        line.check(
            Reason::NotCompared,
            format!("{} in the table couldn't be compared.", parts.join(", ")),
        );
    }
    line
}

/// Say what is so for this protein change alone. That comes first, because every row of a table of
/// proteins is to check, and all of them go on with the same sentence.
fn say_meaning(meaning: &Candidates<'_>, line: &mut Line) {
    // Every field by its name, so that a new one doesn't get lost here.
    let Candidates {
        variant,
        also_listed,
        // `another_name` says these.
        means: _,
        left_out: _,
        clinvar_lists: _,
        is_beside: _,
        // The caller says these for all meanings together.
        older_count: _,
        gene: _,
        gene_today: _,
        fits_canonical: _,
        canonical_has: _,
        changes: _,
    } = *meaning;
    if let Some(said) = meaning.another_name() {
        variant.clone_into(&mut line.read_as);
        line.check(Reason::OldNumbers, said);
    }
    compare_listed(Some(also_listed), false, line);
}

/// A list of substitutions gives no reason to prefer one of them, even if only one has a codon.
fn alternatives(meanings: &[Candidates<'_>]) -> Option<String> {
    if meanings.len() < 2
        || !meanings
            .iter()
            .all(|m| matches!(m.means, "substitution" | "no_codon"))
    {
        return None;
    }
    let (last, rest) = meanings.split_last()?;
    let names = rest
        .iter()
        .map(|m| cells::sanitize(m.variant))
        .collect::<Vec<_>>()
        .join(", ");
    let mut note = format!(
        "This name lists {names} and {}.",
        cells::sanitize(last.variant)
    );
    for meaning in meanings.iter().filter(|m| m.means == "no_codon") {
        note += &format!(" No codon gives {}.", cells::sanitize(meaning.variant));
    }
    Some(note)
}

fn say_candidates(meanings: &[Candidates<'_>], line: &mut Line) {
    for note in meanings.iter().filter_map(Candidates::rename) {
        line.says(Reason::Qualification, note);
    }
    for change in meanings.iter().flat_map(|m| m.changes).take(LISTED) {
        for note in change.warnings() {
            line.says(Reason::Qualification, format!("{}: {note}", change.hgvs_c));
        }
    }
}

/// What a protein change can mean. One of several DNA changes is never the answer.
fn protein(asked: &Asked, result: &SearchResult) -> Line {
    let meanings = result.meanings();
    let alternatives = alternatives(&meanings);
    let changes: Vec<_> = meanings
        .iter()
        .flat_map(|meaning| meaning.changes)
        .collect();
    if changes.is_empty() {
        return Line::refused(
            Reason::OnlyProtein,
            alternatives.unwrap_or_else(|| {
                "No DNA change was found that gives this protein change.".to_owned()
            }),
        );
    }
    let mut proteins: Vec<_> = changes
        .iter()
        .map(|change| change.hgvs_p.as_str())
        .collect();
    proteins.dedup();
    let mut listed: Vec<_> = changes
        .iter()
        .take(LISTED)
        .map(|change| change.hgvs_c.as_str())
        .collect();
    if changes.len() > LISTED {
        listed.push("and others");
    }
    let mut line = Line {
        notes: asked.notes.clone(),
        gene: meanings
            .first()
            .map(|meaning| meaning.gene.to_owned())
            .unwrap_or_default(),
        hgvs_p: if alternatives.is_none() && proteins.len() == 1 {
            proteins.concat()
        } else {
            String::new()
        },
        ..Line::default()
    };
    if let Some(said) = Candidates::older_meanings(&meanings) {
        line.check(Reason::OldNumbers, said);
    }
    let listed = listed.join(", ");
    if let Some(note) = alternatives {
        for meaning in &meanings {
            compare_listed(Some(meaning.also_listed), false, &mut line);
        }
        line.check(
            Reason::OnlyProtein,
            format!("{note} Possible DNA changes: {listed}."),
        );
    } else {
        for meaning in &meanings {
            say_meaning(meaning, &mut line);
        }
        let can = if changes.len() == 1 {
            "one DNA change can give it".to_owned()
        } else {
            format!("{} DNA changes can give it", changes.len())
        };
        line.check(
            Reason::OnlyProtein,
            format!("The table gives only the protein change, and {can}: {listed}."),
        );
    }
    say_candidates(&meanings, &mut line);
    if meanings
        .iter()
        .any(|meaning| meaning.fits_canonical == Some(false))
    {
        line.check(
            Reason::DefaultTranscript,
            "It doesn't fit the gene's default transcript.",
        );
    }
    line
}

fn refusal(name: &str, error: &Problem, answers: &View<'_>) -> Line {
    let message = cells::problem(error);
    if error.is_row_fault() {
        let text = format!("The service failed on this one, so ask again. {message}");
        return Line {
            has_failed: true,
            ..Line::refused(Reason::ServiceFailed, text)
        };
    }
    let mut message = message.into_owned();
    let other = answers.other;
    let is_on = |name: &str| {
        let details = error.details.as_ref();
        details.is_some_and(|details| details.get(name).is_some())
    };
    let mut reason = match error.code.as_str() {
        "reference_mismatch" => Reason::WrongBases,
        "not_found" if names_transcript(name) => Reason::NoTranscript,
        _ => Reason::Refused,
    };
    let has_failed = reason == Reason::WrongBases && has_failed_there(name, answers);
    if has_failed {
        message += &format!(" Whether it fits {other} couldn't be looked up, so ask again.");
    }
    if answers.fit(name) == (Some(false), Some(true)) {
        if !message.contains(&format!("fits {other}")) {
            message += &format!(" It fits {other}.");
        }
        let choose = answers.asker.choose(other, false);
        message += &format!(" If the table is on {other}, {choose}.");
        reason = Reason::Build;
    } else if is_on("variant_assembly") {
        if super::address(name).is_none() {
            let choose = answers.asker.choose(other, true);
            message += &format!(" {choose} for such a table.");
        }
        reason = Reason::Build;
    }
    Line {
        has_failed,
        ..Line::refused(reason, message)
    }
}

fn names_transcript(name: &str) -> bool {
    is_transcript(name.split(':').next().unwrap_or_default())
}

/// The answers for one table, with what all of them say together.
#[derive(Clone, Copy)]
struct Context<'a> {
    answers: &'a View<'a>,
    builds: Builds,
    others: &'a beside::Others,
    columns: &'a beside::Columns,
    /// The table, counted from 0.
    table: usize,
}

impl Context<'_> {
    fn is_open(&self, asked: &Asked) -> bool {
        let there = self.others.needs_there(asked, self.answers);
        self.answers.is_open(asked, self.builds)
            || there.is_some_and(|name| self.answers.there(name).is_none())
    }
}

fn line(asked: &Asked, of: Context<'_>, tally: &mut Tally) -> Line {
    let answers = of.answers;
    let mut line = answer(asked, answers, of.builds, tally);
    let item = asked.name.as_ref().and_then(|name| answers.name(name));
    if matches!(item, Some(BatchItem::Ok { .. })) && !line.is_refused {
        let notes = beside::Others::own_notes(asked, of.columns);
        line.notes.extend(notes);
    }
    if let Some(BatchItem::Ok { result }) = item
        && result.kind() == SearchKind::Variant
        && !line.is_refused
    {
        let (notes, failed) = of.others.compare_row(asked, result, of.columns, answers);
        line.notes.extend(notes);
        if let Some((column, place)) = failed {
            let text = format!(
                "Whether '{place}' is its place on {} couldn't be looked up, so ask again.",
                answers.other
            );
            line.has_failed = true;
            let note = Note::doubt(Reason::ServiceFailed, text);
            line.notes.push(note.on(column));
        }
    }
    if item.is_some() && of.is_open(asked) {
        line.check(Reason::NotAsked, PARTLY);
    }
    let is_other = |(_, name): &&(String, String)| {
        asked.gene.as_ref() != Some(name) && !line.gene.split('|').any(|own| own == name)
    };
    if let Some((place, name)) = asked.named.iter().find(is_other)
        && !line.gene.is_empty()
    {
        let gene = line.gene.replace('|', " and ");
        let text = format!(
            "{place} names {name}, and this is in {gene}, so see which gene this row is about."
        );
        line.check(Reason::OtherGene, text);
    }
    if let Some(note) = &asked.hidden {
        line.notes
            .insert(0, Note::doubt(Reason::HiddenSign, note.as_str()));
    }
    tally.faults += usize::from(line.has_failed);
    line
}

fn answer(asked: &Asked, answers: &View<'_>, builds: Builds, tally: &mut Tally) -> Line {
    let Some(name) = &asked.name else {
        let note = asked.refused.clone();
        return Line::without(note.unwrap_or_else(|| Note::doubt(Reason::NoChange, "")));
    };
    match answers.name(name) {
        Some(BatchItem::Ok { result }) => {
            tally.misfits.see(None);
            match result.kind() {
                SearchKind::Variant => variant(asked, result, answers, builds),
                SearchKind::Changes | SearchKind::Readings => protein(asked, result),
                SearchKind::Unknown => Line::refused(
                    Reason::NewerService,
                    "This kind of answer is newer than this program.",
                ),
            }
        }
        Some(BatchItem::Error { error, .. }) => {
            tally.misfits.see(Some(error));
            let is_named = names_transcript(name) && error.code == "not_found";
            tally.no_transcript += usize::from(is_named);
            refusal(name, error, answers)
        }
        None => Line::refused(Reason::NotAsked, NOT_ASKED),
    }
}

/// What came of a row.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// One word for it.
    pub status: Status,
    /// Why, in the order of the changes.
    pub notes: Vec<Note>,
    /// The text of each of our columns. A row without a variant has only the first two.
    pub cells: Vec<String>,
    /// Whether something about it wasn't asked yet.
    pub is_open: bool,
    /// Whether the service answered for any of its names.
    pub has_answer: bool,
    /// Whether ClinVar puts it into another group than the table does.
    pub differs: bool,
}

/// What a file says about a text that a person wrote for a row.
pub(super) fn corrected(text: &str) -> String {
    format!("Corrected by a person to '{}'.", whole(text))
}

/// The answer for a row: one for each of its changes, with `; ` between them.
fn row(asked: &[Asked], of: Context<'_>, tally: &mut Tally, with_address: bool) -> Answer {
    if asked.is_empty() {
        let cells = [Status::NoVariant.code(), "The row names no variant."];
        return Answer {
            cells: cells.map(str::to_owned).to_vec(),
            ..Answer::default()
        };
    }
    let lines: Vec<_> = asked.iter().map(|one| line(one, of, tally)).collect();
    let status = lines.iter().map(Line::status).max().unwrap_or_default();
    match status {
        Status::NoVariant => {}
        Status::Ok => tally.ok += 1,
        Status::Check => tally.check += 1,
        Status::NotRead => tally.not_read += 1,
    }
    let differs = lines.iter().any(|line| line.differs == Verdict::Other);
    tally.differ += usize::from(differs);
    let is_open = asked.iter().any(|one| of.is_open(one));
    tally.open += usize::from(is_open);
    let mut names = asked.iter().filter_map(|one| one.name.as_ref());
    let has_answer = names.any(|name| of.answers.name(name).is_some());
    let mut notes: Vec<_> = lines.iter().flat_map(|line| line.notes.clone()).collect();
    tally.marks.see(of.table, notes.iter());
    let several = lines.len() > 1;
    let lines: Vec<_> = lines.into_iter().map(Line::cells).collect();
    let mut cells: Vec<String> = (0..HEADINGS.len() - 1 + usize::from(with_address))
        .map(|at| {
            let parts: Vec<_> = lines.iter().filter_map(|line| line.get(at)).collect();
            if parts.iter().all(|part| part.is_empty()) {
                return String::new();
            }
            let part = |part: &String| {
                if several {
                    part.replace(';', ",")
                } else {
                    part.clone()
                }
            };
            parts.into_iter().map(part).collect::<Vec<_>>().join("; ")
        })
        .collect();
    cells.insert(HEADINGS.len() - 1, of.answers.data());
    // A person's own text stands there once and as it is, because the file is the only place for it.
    if let Some(text) = asked.iter().find_map(|one| one.corrected.as_ref()) {
        let note = corrected(text);
        if let Some(cell) = cells.get_mut(1) {
            *cell = format!("{note} {cell}").trim_end().to_owned();
        }
        notes.insert(0, Note::says(Reason::Corrected, note));
    }
    Answer {
        status,
        notes,
        cells,
        is_open,
        has_answer,
        differs,
    }
}

pub(super) fn result_headings(with_address: bool) -> impl Iterator<Item = &'static str> {
    HEADINGS
        .into_iter()
        .chain(with_address.then_some("hgvs_address"))
}

/// Our headings, with a number behind them if the table has some from an earlier run.
fn headings(sheet: &Sheet, header: usize, with_address: bool) -> Vec<String> {
    let there = sheet.row(header);
    let with = |ending: &str| {
        result_headings(with_address)
            .map(|name| format!("{name}{ending}"))
            .collect()
    };
    let is_new = |names: &Vec<String>| {
        !names
            .iter()
            .any(|name| there.iter().any(|head| head.trim() == name))
    };
    let numbered = (2_usize..).map(|number| with(&format!("_{number}")));
    std::iter::once(with(""))
        .chain(numbered)
        .find(is_new)
        .unwrap_or_default()
}

/// What the answers of all rows say together.
#[derive(Clone, Debug, Default)]
pub struct Compared {
    /// How well the places of the tables on each genome build fit it.
    builds: BTreeMap<String, Builds>,
    /// What is so for the other columns of each table.
    columns: Vec<BTreeMap<String, beside::Columns>>,
}

impl Questions {
    /// The places on a chromosome with bases that can be compared, and whether anything names the
    /// genome build of their table.
    pub(super) fn names_with_bases(&self, build: &str) -> impl Iterator<Item = (&str, bool)> {
        self.changes_on(build).filter_map(|asked| {
            let place = asked.on_genome.filter(|place| place.has_bases)?;
            Some((asked.name.as_deref()?, place.is_said))
        })
    }

    /// How many rows stand below the first headings, or belong to a table above them.
    pub fn rows_in(&self) -> usize {
        let first = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Headings));
        let first = first.unwrap_or_default();
        let rows = self.rows.iter().enumerate();
        rows.filter(|(at, row)| *at > first || matches!(row, Row::Changes(_)))
            .count()
    }

    /// Compare the genome builds of the tables, which the answer for each row needs.
    pub fn compare(&self, replies: &Replies) -> Compared {
        let builds = self.builds().into_iter();
        let builds = builds.map(|build| (build.to_owned(), replies.on(build).builds(self)));
        let columns = self.tables.iter().map(|table| {
            let asked = self.changes_in(table.from..table.end);
            let mut groups = BTreeMap::new();
            groups.insert(table.build.clone(), Vec::new());
            for one in asked {
                let build = one.build.unwrap_or(&table.build);
                groups.entry(build.to_owned()).or_default().push(one);
            }
            groups
                .into_iter()
                .map(|(build, group)| {
                    let columns = table.others.compare(group.into_iter(), &replies.on(&build));
                    (build, columns)
                })
                .collect()
        });
        Compared {
            builds: builds.collect(),
            columns: columns.collect(),
        }
    }

    /// The names to ask for on the other genome build, because of the places beside them.
    pub(super) fn names_beside<'a>(
        &'a self,
        answers: &'a View<'a>,
    ) -> impl Iterator<Item = String> {
        let tables = self.tables.iter();
        tables.flat_map(move |table| {
            let asked = self.changes_in(table.from..table.end);
            let names = asked
                .filter(move |one| one.build.unwrap_or(&table.build) == answers.assembly)
                .filter_map(move |one| table.others.needs_there(one, answers));
            names.map(str::to_owned)
        })
    }

    /// What is so for whole columns of a table, counted from 0.
    pub fn about_columns(
        &self,
        table: usize,
        sheet: &Sheet,
        replies: &Replies,
        compared: &Compared,
    ) -> Vec<AboutColumn> {
        let (Some(of), Some(columns)) = (self.tables.get(table), compared.columns.get(table))
        else {
            return Vec::new();
        };
        let taken = (table, of.columns);
        columns
            .iter()
            .flat_map(|(build, group)| of.others.about(sheet, taken, group, &replies.on(build)))
            .collect()
    }

    /// The answer for a row, counted from 0, if it is one below the headings of a table. What it
    /// comes to is added to `tally`.
    pub fn answer(
        &self,
        row: usize,
        replies: &Replies,
        compared: &Compared,
        tally: &mut Tally,
    ) -> Option<Answer> {
        let Row::Changes(asked) = self.rows.get(row)? else {
            return None;
        };
        let at = self.tables.partition_point(|table| table.end <= row);
        let table = self.tables.get(at)?;
        // All changes in a row share its build.
        let build = asked
            .first()
            .and_then(|one| one.build)
            .unwrap_or(&table.build);
        let answers = replies.on(build);
        if !asked.is_empty() && !tally.frequencies.contains_key(build) {
            tally
                .frequencies
                .insert(build.to_owned(), answers.has_gnomad());
        }
        let of = Context {
            answers: &answers,
            builds: compared.builds.get(build).copied().unwrap_or_default(),
            others: &table.others,
            columns: compared.columns.get(at)?.get(build)?,
            table: at,
        };
        Some(self::row(asked, of, tally, self.with_address))
    }
}

/// Puts the cells of our columns together in steps.
#[derive(Clone, Debug)]
pub struct Filling {
    compared: Compared,
    cells: Vec<Vec<String>>,
    tally: Tally,
    /// How many rows stand above the tables.
    above: usize,
}

/// The cells of our columns.
#[derive(Clone, Debug)]
pub struct Filled {
    /// Those of each row of the sheet. If not everything was asked, a last row below the sheet
    /// says so.
    pub cells: Vec<Vec<String>>,
    /// What the rows came to. How many go out isn't known yet.
    pub tally: Tally,
    /// The rows of the finished sheet that aren't rows of a table.
    pub others: usize,
}

impl Filling {
    /// Begin with the first row.
    pub fn new(questions: &Questions, sheet: &Sheet, replies: &Replies) -> Self {
        let (rows, rows_in) = (questions.rows.len(), questions.rows_in());
        let compared = questions.compare(replies);
        let tables = 0..questions.tables.len();
        let columns =
            tables.flat_map(|table| questions.about_columns(table, sheet, replies, &compared));
        let columns = columns.collect();
        Self {
            compared,
            cells: Vec::with_capacity(rows),
            tally: Tally {
                rows_in,
                columns,
                ..Tally::default()
            },
            above: rows - rows_in,
        }
    }

    /// Fill the next rows. Returns whether there are more.
    pub fn step(
        &mut self,
        questions: &Questions,
        sheet: &Sheet,
        replies: &Replies,
        rows: usize,
    ) -> bool {
        let from = self.cells.len();
        for (row, kind) in questions.rows.iter().enumerate().skip(from).take(rows) {
            self.cells.push(match kind {
                Row::Outside => Vec::new(),
                Row::Headings => headings(sheet, row, questions.with_address),
                Row::Changes(_) => {
                    let answer = questions.answer(row, replies, &self.compared, &mut self.tally);
                    answer.unwrap_or_default().cells
                }
            });
        }
        self.cells.len() < questions.rows.len()
    }

    /// All cells, once no step is left.
    pub fn finish(mut self) -> Filled {
        let tally = &mut self.tally;
        tally.without = tally.rows_in - tally.ok - tally.check - tally.not_read;
        let mut others = self.above;
        if tally.open > 0 {
            others += 1;
            let text = format!(
                "This table isn't finished. For {} of its {} rows not everything was asked, and each of them says so. Check the table again to finish it.",
                tally.open, tally.rows_in
            );
            self.cells.push(vec![UNFINISHED.to_owned(), text]);
        }
        Filled {
            cells: self.cells,
            tally: self.tally,
            others,
        }
    }
}

impl Filled {
    /// The finished table as a workbook, whose sheet has this many rows when it is read again.
    pub fn as_book(mut self, bytes: Vec<u8>, rows: usize) -> Finished {
        self.tally.rows_out = rows.saturating_sub(self.others);
        Finished {
            bytes,
            tally: self.tally,
        }
    }

    /// The finished table as a text: the same one with our columns behind it.
    pub fn as_text(self, sheet: &Sheet) -> Finished {
        let (bytes, rows) = sheet.with_columns(
            &self.cells,
            self.cells
                .iter()
                .map(Vec::len)
                .max()
                .unwrap_or(HEADINGS.len()),
        );
        self.as_book(bytes, rows)
    }
}

impl Questions {
    /// The cells of our columns for the whole sheet at once.
    pub fn fill(&self, sheet: &Sheet, replies: &Replies) -> Filled {
        let mut filling = Filling::new(self, sheet, replies);
        while filling.step(self, sheet, replies, usize::MAX) {}
        filling.finish()
    }
}
