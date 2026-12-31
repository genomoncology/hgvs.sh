//! The columns of variants that weren't taken for the lookup. What we can read there is compared,
//! and a row whose parts can't be true together is never `ok`. A row speaks only about itself: what
//! is so for a whole column is said once for the file.

use super::{
    super::{BatchItem, SearchResult, TranscriptName},
    columns,
    cut::{proteins, read_changes, shown},
    facts::Fact,
    lookup::{Asker, View},
    note::{Note, Reason, Settles},
    place::{Edit, Named, Place, only_chromosome, only_number, read},
    questions::Asked,
    remarks::Remark,
    same_protein::same_protein,
    sheet::Sheet,
};
use std::collections::{BTreeMap, BTreeSet};

/// A column with the number of a place, which has its chromosome in another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Number {
    pub(super) column: usize,
    /// The column with the number where it ends.
    pub(super) end: Option<usize>,
    pub(super) chromosome: usize,
    /// Whether its heading says that it counts on a chromosome.
    pub(super) is_said: bool,
}

/// What the columns hold that weren't taken. They are counted from 0.
#[derive(Clone, Debug, Default)]
pub(super) struct Beside {
    /// More DNA changes.
    pub(super) dna: Vec<usize>,
    /// More protein changes.
    pub(super) protein: Vec<usize>,
    /// Places in the genome.
    pub(super) places: Vec<usize>,
    /// The chromosome alone.
    pub(super) chromosomes: Vec<usize>,
    pub(super) numbers: Vec<Number>,
    /// What wasn't compared: more genes, a number without a chromosome, and places that mostly can't
    /// be read. Such a column can be among `places` too, for those that can.
    pub(super) open: Vec<usize>,
    /// The rows whose star names are never sent.
    pub(super) kept_stars: Vec<std::ops::Range<usize>>,
}

/// What such a column holds.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Holds {
    /// Something that is neither looked up nor compared.
    #[serde(rename = "not_compared")]
    Open,
    /// More DNA changes. They are compared, and not looked up.
    Dna,
    /// More protein changes. They are compared with the one that was taken.
    Protein,
    /// Places in the genome. They are compared with the answer.
    Place,
}

/// A column with variants that wasn't taken for the lookup.
#[derive(Clone, Copy, Debug)]
pub struct LeftOut<'a> {
    /// Its heading.
    pub heading: &'a str,
    /// Its number, counted from 1.
    pub number: usize,
    /// What it holds.
    pub holds: Holds,
}

/// The places in one column of a row.
#[derive(Clone, Debug)]
pub(super) struct Given {
    column: usize,
    places: Vec<Place>,
}

impl Beside {
    /// Each column once with what it holds, in the order of the table.
    pub(super) fn all(&self) -> Vec<(usize, Holds)> {
        let of = |columns: &[usize], holds| {
            let columns = columns.iter().map(|column| (*column, holds));
            columns.collect::<Vec<_>>()
        };
        let numbers = self.numbers.iter();
        let numbers: Vec<_> = numbers
            .flat_map(|number| [Some(number.column), number.end])
            .flatten()
            .collect();
        let mut all = of(&self.open, Holds::Open);
        all.extend(of(&self.dna, Holds::Dna));
        all.extend(of(&self.protein, Holds::Protein));
        all.extend(of(&self.places, Holds::Place));
        all.extend(of(&self.chromosomes, Holds::Place));
        all.extend(of(&numbers, Holds::Place));
        all.sort_unstable();
        all.dedup_by_key(|(column, _)| *column);
        all
    }
}

/// The change of a name that is asked for, such as `c.34G>A`, and what stands before it.
fn parts(name: &str) -> (&str, &str) {
    let (before, rest) = name.split_once([':', ' ']).unwrap_or(("", name));
    (before, rest.split(' ').next().unwrap_or_default())
}

/// A change such as `c.34G>A`, with its kind.
fn edit(change: &str) -> Option<(char, Edit)> {
    let (kind, change) = change.split_once('.')?;
    let kind = kind.chars().next()?;
    Some((kind, Edit::of(kind, change)?))
}

/// An accession without its version.
fn base(name: &str) -> &str {
    let name = crate::core::transcripts::transcript(name).unwrap_or(name);
    name.split('.').next().unwrap_or_default()
}

/// What a column with other changes says about the one of a row.
#[derive(Clone, Debug)]
pub(super) struct Own {
    column: usize,
    /// Whether it can be the change that is asked for. None if nobody can tell.
    fits: Option<bool>,
    /// What to say in the row, unless the column is about other findings.
    note: Option<Note>,
}

/// What a cell with other DNA changes says about those that are asked for. If it has several, one that
/// fits is enough.
fn other_dna(cell: &str, heading: &str, asked: &[Asked]) -> (Option<bool>, Option<Note>) {
    let named = asked.iter().filter_map(|one| one.name.as_deref());
    let named: Vec<_> = named.map(parts).collect();
    let (mut fits, mut note) = (None, None);
    for one in read_changes(cell).found {
        if one.address.is_some() || !one.change.starts_with(['c', 'n']) {
            continue;
        }
        let on = one.reference.as_deref();
        let before = on.map(|on| format!("{on}:")).unwrap_or_default();
        let text = shown(&format!("{before}{}", one.change));
        let Some((kind, own)) = edit(&one.change).filter(|_| one.problem.is_none()) else {
            let text = format!("'{text}' in '{heading}' wasn't looked up or compared.");
            note = note.or(Some(Note::says(Reason::NotCompared, text)));
            continue;
        };
        // On another transcript the same variant can have another name, and on a chromosome it has.
        let can_be = |(before, change): &(&str, &str)| {
            let is_elsewhere = on.is_some_and(|on| base(on) != base(before));
            let (_, theirs) = edit(change).filter(|(other, _)| !is_elsewhere && *other == kind)?;
            Some(own.can_be(&theirs))
        };
        let said: Vec<_> = named.iter().map(can_be).collect();
        if said.contains(&Some(true)) {
            return (Some(true), None);
        }
        if said.is_empty() || said.contains(&None) || fits.is_some() {
            continue;
        }
        fits = Some(false);
        note = Some(Note::doubt(
            Reason::NotCompared,
            format!(
                "The row has another DNA change, '{text}' in '{heading}', and only the first one was looked up."
            ),
        ));
    }
    (fits, note)
}

/// Whether a DNA change in another column matches the answer of a star name.
fn dna_fits(on: Option<&str>, change: &str, asked: &Asked, result: &SearchResult) -> Option<bool> {
    let (kind, own) = edit(change)?;
    let mut compared = false;
    for name in result.names.iter().flatten() {
        let is_on = match on {
            Some(on) => base(on) == base(&name.transcript),
            None => asked.gene.as_ref().is_none_or(|gene| name.has_gene(gene)),
        };
        if !is_on {
            continue;
        }
        let Some(hgvs_c) = name.hgvs_c.as_deref() else {
            continue;
        };
        let Some((other, theirs)) = edit(parts(hgvs_c).1) else {
            continue;
        };
        if other != kind {
            continue;
        }
        compared = true;
        if own.can_be(&theirs) {
            return Some(true);
        }
    }
    compared.then_some(false)
}

/// DNA changes from a column beside a star name, saved to compare after the service answers.
fn star_dna_changes(
    sheet: &Sheet,
    header: usize,
    row: usize,
    columns: &[usize],
) -> Vec<(usize, String, Option<String>, String)> {
    let mut found = Vec::new();
    for &column in columns {
        let title = shown(sheet.cell(header, column).trim());
        for one in read_changes(sheet.cell(row, column)).found {
            if one.address.is_none() && one.problem.is_none() && one.change.starts_with(['c', 'n'])
            {
                found.push((column, title.clone(), one.reference, one.change));
            }
        }
    }
    found
}

/// Compare DNA changes from other columns against a star name's answer.
fn compare_beside_dna(
    asked: &Asked,
    result: &SearchResult,
    columns: &Columns,
    open: &mut Vec<Note>,
) -> bool {
    let (mut confirmed, mut contradicted) = (false, false);
    for (at, heading, on, change) in &asked.beside_dna {
        if columns.0.get(at).is_some_and(Column::is_other_finding) {
            continue;
        }
        let text = || {
            let before = on.as_deref().map(|on| format!("{on}:")).unwrap_or_default();
            shown(&format!("{before}{change}"))
        };
        match dna_fits(on.as_deref(), change, asked, result) {
            Some(true) => confirmed = true,
            Some(false) => {
                contradicted = true;
                open.push(
                    Note::doubt(
                        Reason::NotCompared,
                        format!(
                            "'{}' in '{heading}' isn't the DNA change of this answer.",
                            text()
                        ),
                    )
                    .on(*at),
                );
            }
            None => {
                contradicted = true;
                open.push(
                    Note::says(
                        Reason::NotCompared,
                        format!(
                            "'{}' in '{heading}' wasn't compared with this answer.",
                            text()
                        ),
                    )
                    .on(*at),
                );
            }
        }
    }
    confirmed && !contradicted
}

/// The same for a cell with other protein changes.
fn other_protein(
    cell: &str,
    heading: &str,
    bare: bool,
    asked: &[Asked],
) -> (Option<bool>, Option<Note>) {
    let named: Vec<_> = asked
        .iter()
        .filter_map(|one| one.name.as_deref())
        .flat_map(|name| name.split(' ').filter(|part| part.starts_with("p.")))
        .chain(asked.iter().filter_map(|one| one.star_protein.as_deref()))
        .collect();
    let found = proteins(cell, bare);
    let Some(first) = found.first() else {
        return (None, None);
    };
    let pairs = found
        .iter()
        .flat_map(|one| named.iter().map(move |name| same_protein(name, one)));
    let said: Vec<_> = pairs.collect();
    if said.contains(&Some(true)) {
        return (Some(true), None);
    }
    let text = shown(first);
    if said.is_empty() || said.contains(&None) {
        let text = format!("'{text}' in '{heading}' wasn't compared.");
        return (None, Some(Note::says(Reason::NotCompared, text)));
    }
    let text = format!(
        "The row has another protein change, '{text}' in '{heading}', and only the first one was compared."
    );
    (Some(false), Some(Note::doubt(Reason::NotCompared, text)))
}

/// A protein change that stands with a DNA name in one cell of a column that isn't looked up. It
/// belongs to that name.
#[derive(Clone, Debug)]
pub(super) struct Pair {
    column: usize,
    heading: String,
    /// The accession before the DNA change, and the change. None if a place stands there instead.
    dna: Option<(Option<String>, String)>,
    places: Vec<Place>,
    protein: String,
}

/// The protein changes of a cell, each with what it stands beside.
fn pairs(cell: &str, column: usize, heading: &str) -> Vec<Pair> {
    let on_transcript = |change: &str| change.starts_with(['c', 'n']);
    let mut found = read_changes(cell).found;
    found.retain(|one| on_transcript(&one.change));
    let mut own = proteins(cell, false).into_iter();
    let only = own.next().filter(|_| own.next().is_none());
    let pair = |dna, places, protein| Pair {
        column,
        heading: heading.to_owned(),
        dna,
        places,
        protein,
    };
    if found.is_empty() {
        let only = only.map(|protein| pair(None, read(cell).places, protein));
        return only.into_iter().collect();
    }
    let only = only.filter(|_| found.len() == 1);
    let found = found.into_iter().filter_map(|one| {
        let protein = one.protein.or_else(|| only.clone())?;
        Some(pair(Some((one.reference, one.change)), Vec::new(), protein))
    });
    found.collect()
}

impl Pair {
    /// The names of an answer that this one stands beside. None if it's another variant, or one that
    /// nobody looked up.
    fn names<'r>(
        &self,
        asked: &Asked,
        result: &'r SearchResult,
        fits: impl Fn(&Given) -> bool,
    ) -> Vec<&'r TranscriptName> {
        let read = result.read_as.as_ref();
        let read = read.and_then(|read| read.name.split(':').next());
        let looked_up = parts(asked.name.as_deref().unwrap_or_default()).1;
        let is_read = |name: &TranscriptName| Some(name.transcript.as_str()) == read;
        let is_on_genome = looked_up.starts_with(['g', 'm']);
        let names = result.names.iter().flatten();
        let Some((on, change)) = &self.dna else {
            let given = Given {
                column: self.column,
                places: self.places.clone(),
            };
            let is_it = !self.places.is_empty() && fits(&given);
            let names = names.filter(|name| is_it && (is_on_genome || is_read(name)));
            return names.collect();
        };
        let is_same = |other: &str| {
            let (own, theirs) = (edit(change), edit(other));
            own.zip(theirs)
                .is_some_and(|((kind, own), (other, theirs))| kind == other && own.is_as(&theirs))
        };
        let is_it = |name: &&TranscriptName| {
            let is_on = match on {
                Some(on) => base(on) == base(&name.transcript),
                None => is_on_genome || is_read(name),
            };
            let given = name.hgvs_c.as_deref().map(|name| parts(name).1);
            is_on && (is_read(name) && is_same(looked_up) || given.is_some_and(is_same))
        };
        names.filter(is_it).collect()
    }

    /// Compare it with the protein change of the answer, if it stands beside the change that was
    /// looked up.
    fn compare(
        &self,
        asked: &Asked,
        result: &SearchResult,
        fits: impl Fn(&Given) -> bool,
    ) -> Option<Note> {
        let names = self.names(asked, result, fits);
        let first = names.first()?;
        let given = asked.name.as_deref().unwrap_or_default().split(' ');
        let mut given = given.filter(|part| part.starts_with("p."));
        if given.any(|given| same_protein(given, &self.protein) == Some(true)) {
            return None;
        }
        fn protein_of(name: &TranscriptName) -> Option<&str> {
            name.protein.as_ref()?.hgvs_p.as_deref()
        }
        let is_it = |name: &&TranscriptName| same_protein(&self.protein, protein_of(name)?);
        let said: Vec<_> = names.iter().map(is_it).collect();
        if said.contains(&Some(true)) {
            return None;
        }
        let own = format!("'{}' in '{}'", shown(&self.protein), self.heading);
        let note = if said.contains(&None) {
            Note::says(
                Reason::NotCompared,
                format!("{own} wasn't compared with this answer."),
            )
        } else {
            let theirs = protein_of(first).unwrap_or_default();
            let theirs = theirs.rsplit(':').next().unwrap_or_default();
            Note::doubt(
                Reason::OtherProtein,
                format!("{own} isn't the protein change of this answer, which is {theirs}."),
            )
        };
        Some(note.on(self.column))
    }
}

/// What the protein changes say that stand beside another DNA name in the row. The places are those of
/// the answer on both builds.
fn own_proteins(
    asked: &Asked,
    result: &SearchResult,
    [here, there]: [&[Place]; 2],
    answers: &View<'_>,
) -> Vec<Note> {
    let fits = |given: &Given| {
        let fit = given.fit(here, there, answers);
        fit.here == Some(true) || fit.there == Some(true)
    };
    let pairs = asked.pairs.iter();
    pairs
        .filter_map(|pair| pair.compare(asked, result, fits))
        .collect()
}

/// The columns of one table with the genome build that each names.
#[derive(Clone, Debug, Default)]
pub(super) struct Others {
    pub(super) columns: Beside,
    /// The build of each column with places, by its number: its heading, a title or a person says it.
    pub(super) builds: Vec<(usize, String)>,
    /// The columns whose heading says that they hold protein changes, so that G12S is one.
    pub(super) bare: Vec<usize>,
}

impl Others {
    fn build(&self, column: usize) -> Option<&str> {
        let mut builds = self.builds.iter().filter(|(of, _)| *of == column);
        builds.next().map(|(_, build)| build.as_str())
    }

    /// Whether a column is on a build that can't be asked for, such as GRCh36.
    fn is_elsewhere(&self, column: usize, answers: &View<'_>) -> bool {
        let build = self.build(column);
        build.is_some_and(|build| build != answers.assembly && build != answers.other)
    }

    /// Whether the answer on the other build matters for a place too.
    fn needs_other(&self, given: &Given, here: &[Place], answers: &View<'_>) -> bool {
        let is_there = self.build(given.column) == Some(answers.other);
        !self.is_elsewhere(given.column, answers) && given.needs_other(is_there, here, answers)
    }

    /// Whether the numbers of a column can be of anything, because its heading doesn't say it.
    fn is_vague(&self, column: usize) -> bool {
        let mut numbers = self.columns.numbers.iter();
        numbers.any(|number| number.column == column && !number.is_said)
    }

    fn given_places(
        &self,
        sheet: &Sheet,
        header: usize,
        row: usize,
        notes: &mut Vec<Note>,
    ) -> Vec<Given> {
        let of = &self.columns;
        let heading = |column: usize| shown(sheet.cell(header, column).trim());
        let mut given: Vec<Given> = Vec::new();
        let chromosome = |column: usize| only_chromosome(sheet.cell(row, column));
        for column in of.chromosomes.iter().copied() {
            given.extend(chromosome(column).map(|place| Given {
                column,
                places: vec![place],
            }));
        }
        for column in of.dna.iter().chain(&of.places).copied() {
            if sheet.has(row, column, Fact::Unlabelled)
                && !columns::says_address(sheet.cell(header, column))
            {
                continue;
            }
            let cell = sheet.cell(row, column);
            let found = read(cell);
            if found.is_unread && !of.open.contains(&column) {
                let text = format!(
                    "'{}' in '{}' wasn't compared.",
                    shown(cell.trim()),
                    heading(column)
                );
                notes.push(Note::says(Reason::NotCompared, text));
            }
            if !found.places.is_empty() {
                given.push(Given {
                    column,
                    places: found.places,
                });
            }
        }
        for number in &of.numbers {
            let of = |column: usize| only_number(sheet.cell(row, column));
            if let (Some(place), Some(first)) = (chromosome(number.chromosome), of(number.column)) {
                given.push(Given {
                    column: number.column,
                    places: vec![place.with_numbers(
                        sheet.cell(row, number.column),
                        first,
                        number.end.and_then(of),
                    )],
                });
            }
        }
        given
    }

    /// Note for a row what the columns that weren't taken say about its changes.
    pub(super) fn note(&self, sheet: &Sheet, header: usize, row: usize, asked: &mut [Asked]) {
        let of = &self.columns;
        let heading = |column: usize| shown(sheet.cell(header, column).trim());
        let (mut own, mut notes) = (Vec::new(), Vec::new());
        let with_names = of.dna.iter().chain(&of.places).copied();
        let with_names = with_names.filter(|column| sheet.has(row, *column, Fact::Protein));
        let pairs: Vec<_> = with_names
            .flat_map(|column| pairs(sheet.cell(row, column), column, &heading(column)))
            .collect();
        let mut names = |column: usize, (fits, note): (Option<bool>, Option<Note>)| {
            if fits.is_some() || note.is_some() {
                own.push(Own { column, fits, note });
            }
        };
        let star_dna = if asked.iter().any(|one| one.is_star) {
            star_dna_changes(sheet, header, row, &of.dna)
        } else {
            for &column in &of.dna {
                names(
                    column,
                    other_dna(sheet.cell(row, column), &heading(column), asked),
                );
            }
            Vec::new()
        };
        for column in of.protein.iter().copied() {
            let (cell, bare) = (sheet.cell(row, column), self.bare.contains(&column));
            names(column, other_protein(cell, &heading(column), bare, asked));
        }
        let given = self.given_places(sheet, header, row, &mut notes);
        let count = asked.len();
        for (at, one) in asked.iter_mut().enumerate() {
            if one.name.is_none() {
                continue;
            }
            one.notes.append(&mut notes);
            one.own.append(&mut own);
            one.pairs.clone_from(&pairs);
            if one.is_star {
                one.beside_dna.clone_from(&star_dna);
            }
            // As many places as changes are one for each.
            one.beside = given
                .iter()
                .map(|given| given.for_change(at, count))
                .collect();
        }
    }
}

/// The answer for a change on the genome build that isn't asked for.
enum There {
    Is(Vec<Place>),
    /// The service doesn't have it.
    No,
    Failed,
    /// It wasn't asked yet.
    Open,
}

/// The places of an answer.
fn places_of(result: &SearchResult) -> Vec<Place> {
    let name = result.hgvs_g.as_deref().into_iter();
    name.filter_map(Place::of_answer).collect()
}

/// The name to ask for on the other genome build. A place is another variant there, so it is the
/// name on a transcript.
fn name_there<'a>(asked: &'a Asked, result: &'a SearchResult) -> Option<&'a str> {
    if asked.on_genome.is_none() {
        return asked.name.as_deref();
    }
    let mut names = result.names.iter().flatten();
    names.find_map(|name| name.hgvs_c.as_deref())
}

fn there(name: Option<&str>, result: &SearchResult, answers: &View<'_>) -> There {
    let Some(name) = name.filter(|_| answers.has_other) else {
        return There::No;
    };
    let transcript = |result: &SearchResult| {
        let read = result.read_as.as_ref()?;
        let is_open = read.chose_default_transcript;
        is_open.then(|| base(read.name.split(':').next().unwrap_or_default()).to_owned())
    };
    match answers.there(name) {
        None => There::Open,
        // The default transcript can be another one there, and then the variant can be too.
        Some(BatchItem::Ok { result: other }) if transcript(other) == transcript(result) => {
            let places = places_of(other);
            if places.is_empty() {
                There::No
            } else {
                There::Is(places)
            }
        }
        Some(BatchItem::Error { error, .. }) if error.is_row_fault() => There::Failed,
        Some(_) => There::No,
    }
}

/// Whether the places of a cell can be the answer's: on the build that is asked for, and on the other
/// one. None if nobody can tell.
#[derive(Clone, Copy, Debug, Default)]
struct Fit {
    here: Option<bool>,
    there: Option<bool>,
}

/// On which build a place is.
enum On {
    Here,
    There,
    Unknown,
    /// Neither of the two.
    Elsewhere,
}

impl Given {
    fn for_change(&self, at: usize, count: usize) -> Self {
        Self {
            column: self.column,
            places: match self.places.get(at) {
                Some(own) if self.places.len() == count => vec![own.clone()],
                _ => self.places.clone(),
            },
        }
    }

    /// Whether one of them is a number that can be a place.
    pub(super) fn has_number(&self) -> bool {
        self.places.iter().any(Place::can_be_a_place)
    }

    fn on(place: &Place, here: &[Place], there: &[Place], answers: &View<'_>) -> On {
        match place.named {
            _ if place.is_on_both() => On::Here,
            None => On::Unknown,
            Some(Named::Build(build)) if build == answers.assembly => On::Here,
            Some(Named::Build(build)) if build == answers.other => On::There,
            Some(Named::Build(_)) => On::Elsewhere,
            named if here.iter().any(|answer| answer.named == named) => On::Here,
            named if there.is_empty() || there.iter().any(|answer| answer.named == named) => {
                On::There
            }
            Some(Named::Version(_)) => On::Elsewhere,
        }
    }

    fn is_on_chromosome(&self, here: &[Place]) -> bool {
        let mut places = self.places.iter();
        places.any(|place| here.iter().any(|answer| place.is_on_chromosome_of(answer)))
    }

    fn fit_one(place: &Place, here: &[Place], there: &[Place], answers: &View<'_>) -> Fit {
        let can_be = |answers: &[Place]| {
            (!answers.is_empty()).then(|| answers.iter().any(|answer| place.can_be(answer)))
        };
        let both = |fits| Fit {
            here: fits,
            there: fits,
        };
        match Self::on(place, here, there, answers) {
            On::Here => both(can_be(here)),
            On::There => both(can_be(there)),
            On::Elsewhere => both(None),
            On::Unknown => Fit {
                here: can_be(here),
                there: can_be(there),
            },
        }
    }

    /// If a cell has several places for one change, one that fits is enough.
    fn fit(&self, here: &[Place], there: &[Place], answers: &View<'_>) -> Fit {
        let better = |one: Option<bool>, other: Option<bool>| match (one, other) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (None, _) | (_, None) => None,
            _ => Some(false),
        };
        let mut all = self
            .places
            .iter()
            .map(|place| Self::fit_one(place, here, there, answers));
        let first = all.next().unwrap_or_default();
        all.fold(first, |one, other| Fit {
            here: better(one.here, other.here),
            there: better(one.there, other.there),
        })
    }

    /// Whether a cell's places confirm a star name without any place contradicting both builds.
    fn check_star_places(
        &self,
        here: &[Place],
        there: &[Place],
        is_there: bool,
        is_waiting: bool,
        answers: &View<'_>,
        open: &mut Vec<Note>,
    ) -> bool {
        let (mut confirms, mut bad) = (false, None);
        for place in &self.places {
            let one = Self::fit_one(place, here, there, answers);
            let on_build = if is_there { one.there } else { one.here };
            if on_build == Some(true) && place.is_change {
                confirms = true;
            } else if one.here != Some(true) && one.there != Some(true) {
                bad = bad.or(Some(&place.text));
            }
        }
        if let Some(other) = bad {
            if !is_waiting {
                open.push(
                    Note::doubt(
                        Reason::OtherPlace,
                        format!("'{other}' isn't the place of this answer."),
                    )
                    .on(self.column),
                );
            }
            return false;
        }
        confirms
    }

    /// Whether the place on the other build matters too. `is_there` tells whether the column names
    /// that build.
    fn needs_other(&self, is_there: bool, here: &[Place], answers: &View<'_>) -> bool {
        self.is_on_chromosome(here)
            && self
                .places
                .iter()
                .filter(|place| place.can_be_a_place())
                .any(|place| match Self::on(place, here, &[], answers) {
                    On::There => true,
                    On::Unknown => is_there || !here.iter().any(|answer| place.can_be(answer)),
                    On::Here | On::Elsewhere => false,
                })
    }
}

/// What the rows of a table say about one of its columns with places.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    rows: usize,
    /// The rows whose place fits only the build that is asked for, and only the other one.
    only_here: usize,
    only_there: usize,
    fits: usize,
    /// The rows where nobody can tell on that build, and on the other one.
    open_here: usize,
    open_there: usize,
    /// Whether it is taken for one on the other build.
    is_there: bool,
    /// Whether it isn't compared, which is said once.
    is_open: bool,
    /// The rows that name a change of their own there, and those where it can't be the row's.
    own: usize,
    differs: usize,
}

/// How many rows it takes to tell that a column is about something else.
const ENOUGH: usize = 3;

impl Column {
    /// Whether most of its changes are other findings, such as a patient's second one. Nothing speaks
    /// against a row then.
    fn is_other_finding(&self) -> bool {
        self.own >= ENOUGH && self.differs * 2 > self.own
    }
}

/// What is so for the columns with places of one table.
#[derive(Clone, Debug, Default)]
pub(super) struct Columns(BTreeMap<usize, Column>);

/// What is so for a whole column, to be said once for the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AboutColumn {
    /// Its heading.
    heading: String,
    /// Its number, counted from 1.
    number: usize,
    /// Whether another column of the table looks the same by its heading.
    is_repeated: bool,
    /// The build that is asked for, and the other one.
    builds: (String, &'static str),
    is: About,
    /// Its table and the column that rows are marked for, both counted from 0.
    at: (usize, usize),
    /// Whether something was looked up from it too.
    is_taken: bool,
}

/// The columns that rows were marked for, each with its table. A mark that is about what was looked
/// up has no column of its own, so it counts for each that was taken.
#[derive(Clone, Debug, Default)]
pub struct Marks(BTreeSet<(usize, Option<usize>)>);

impl Marks {
    /// Take in the notes of a row, once no other one follows.
    pub(super) fn see<'n>(&mut self, table: usize, notes: impl Iterator<Item = &'n Note>) {
        let doubts = notes.filter(|note| note.is_doubt);
        self.0.extend(doubts.map(|note| (table, note.column)));
    }

    /// Whether the line about other findings has to leave out that no row is marked for a column.
    fn contradict(&self, column: &AboutColumn) -> bool {
        if column.is != About::OtherFindings {
            return false;
        }
        let (table, at) = column.at;
        self.0.contains(&(table, Some(at))) || column.is_taken && self.0.contains(&(table, None))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// Its places were compared, and nothing else is to be said.
    Compared,
    /// Its places weren't compared.
    Open,
    /// Most of its changes are others than those of the rows.
    OtherFindings,
    /// They fit the other build, and not the one that is asked for.
    FitsOther,
    /// Its heading names the other build, and they fit the one that is asked for.
    FitsThis,
}

impl AboutColumn {
    /// One line for all columns of which the same is so. `place` says where a column with this number
    /// stands, for headings that come more than once.
    pub(super) fn remarks(
        columns: &[Self],
        marks: &Marks,
        asker: Asker,
        place: impl Fn(usize) -> String,
    ) -> Vec<Remark> {
        let mut said: Vec<(&Self, Vec<String>)> = Vec::new();
        for column in columns {
            // A general statement of comparison would also cover the rows set aside.
            if column.is == About::Compared
                && columns
                    .iter()
                    .any(|other| other.at == column.at && other.is != About::Compared)
            {
                continue;
            }
            let name = if column.heading.is_empty() {
                format!("column {}", column.number)
            } else if column.is_repeated {
                format!("'{}' ({})", column.heading, place(column.number))
            } else {
                format!("'{}'", column.heading)
            };
            let name = if columns
                .iter()
                .any(|other| other.at == column.at && other.builds != column.builds)
            {
                format!("{name} on {}", column.builds.0)
            } else {
                name
            };
            let is_same = |other: &Self| {
                (&other.builds, other.is, marks.contradict(other))
                    == (&column.builds, column.is, marks.contradict(column))
            };
            match said.iter_mut().find(|(other, _)| is_same(other)) {
                Some((_, names)) if names.contains(&name) => {}
                Some((_, names)) => names.push(name),
                None => said.push((column, vec![name])),
            }
        }
        said.iter()
            .map(|(one, names)| one.remark(names, asker, marks))
            .collect()
    }

    fn remark(&self, names: &[String], asker: Asker, marks: &Marks) -> Remark {
        let (names, hold) = match names {
            [name] => (name.clone(), "holds"),
            [names @ .., last] => (format!("{} and {last}", names.join(", ")), "hold"),
            [] => (String::new(), "holds"),
        };
        let (here, other) = (&self.builds.0, self.builds.1);
        let text = match self.is {
            About::Compared => format!(
                "{names} {hold} places in the genome. They weren't looked up, only compared with the answers."
            ),
            About::Open => format!("What {names} {hold} wasn't compared with the answers."),
            About::OtherFindings if marks.contradict(self) => format!(
                "Most changes in {names} aren't the ones that were looked up. They count as other findings."
            ),
            About::OtherFindings => format!(
                "Most changes in {names} aren't the ones that were looked up. They count as other findings, and no row is to check for them."
            ),
            About::FitsThis => format!("Most places in {names} fit {here} and not {other}."),
            About::FitsOther => format!(
                "Most places in {names} fit {other} and not {here}. If the table is on {other}, {}.",
                asker.choose(other, false)
            ),
        };
        Remark {
            text,
            // What was compared, each row says itself.
            is_warning: self.is != About::Compared,
            choice: (self.is == About::FitsOther).then_some((Settles::Assembly, other)),
        }
    }
}

/// The answer of a change that was found, if it has one.
fn result_of<'r>(asked: &Asked, answers: &View<'r>) -> Option<&'r SearchResult> {
    match answers.name(asked.name.as_deref()?)? {
        BatchItem::Ok { result } => Some(result),
        BatchItem::Error { .. } => None,
    }
}

impl Others {
    /// The name that has to be asked for on the other genome build to compare the places of a row.
    pub(super) fn needs_there<'a>(&self, asked: &'a Asked, answers: &View<'a>) -> Option<&'a str> {
        if asked.beside.is_empty() || !answers.has_other {
            return None;
        }
        let result = result_of(asked, answers)?;
        let here = places_of(result);
        let is_needed = |given: &Given| self.needs_other(given, &here, answers);
        let is_needed = asked.beside.iter().any(is_needed);
        name_there(asked, result).filter(|_| is_needed)
    }

    /// Whether a place fits neither build that its column can be on.
    fn differs(&self, column: usize, fit: Fit, answers: &View<'_>) -> bool {
        let build = self.build(column);
        match (fit.here, fit.there) {
            (Some(false), Some(false)) => true,
            (Some(false), None) => build == Some(answers.assembly),
            (None, Some(false)) => build == Some(answers.other),
            _ => false,
        }
    }

    /// Go through the rows of a table once, to see what is so for each of its columns.
    pub(super) fn compare<'q>(
        &self,
        asked: impl Iterator<Item = &'q Asked>,
        answers: &View<'_>,
    ) -> Columns {
        let mut columns: BTreeMap<usize, Column> = BTreeMap::new();
        for one in asked {
            let Some(result) = result_of(one, answers) else {
                continue;
            };
            for own in &one.own {
                let column = columns.entry(own.column).or_default();
                column.own += usize::from(own.fits.is_some());
                column.differs += usize::from(own.fits == Some(false));
            }
            for (at, _, on, change) in &one.beside_dna {
                let fits = dna_fits(on.as_deref(), change, one, result);
                let column = columns.entry(*at).or_default();
                column.own += usize::from(fits.is_some());
                column.differs += usize::from(fits == Some(false));
            }
            if one.beside.is_empty() {
                continue;
            }
            let here = places_of(result);
            let (there, is_missing) = match there(name_there(one, result), result, answers) {
                There::Is(places) => (places, false),
                There::No => (Vec::new(), false),
                There::Failed | There::Open => (Vec::new(), answers.has_other),
            };
            for given in &one.beside {
                let column = columns.entry(given.column).or_default();
                // An answer that is missing says nothing about the column.
                let is_missing = is_missing && self.needs_other(given, &here, answers);
                if is_missing || here.is_empty() {
                    continue;
                }
                let is_there = given.is_on_chromosome(&here);
                let fit = given.fit(&here, &there, answers);
                // A name on a transcript in the same column says more.
                let is_own = given.places.iter().any(|place| place.is_change)
                    && !one.own.iter().any(|own| own.column == given.column);
                let differs = !is_there || self.differs(given.column, fit, answers);
                column.own += usize::from(is_own);
                column.differs += usize::from(is_own && differs);
                if !is_there {
                    continue;
                }
                column.rows += 1;
                column.only_here += usize::from((fit.here, fit.there) == (Some(true), Some(false)));
                column.only_there +=
                    usize::from((fit.here, fit.there) == (Some(false), Some(true)));
                let fits = fit.here == Some(true) || fit.there == Some(true);
                column.fits += usize::from(fits);
                let is_named = self.build(given.column).is_some();
                let is_open =
                    fit.here.is_none() || !is_named && (fit.here, fit.there) == (Some(false), None);
                column.open_here += usize::from(is_open);
                column.open_there += usize::from(fit.there.is_none());
            }
        }
        for (number, column) in &mut columns {
            column.is_there = if self.build(*number) == Some(answers.other) {
                column.only_here * 2 <= column.rows
            } else {
                column.only_there * 2 > column.rows
            };
            let open = if column.is_there {
                column.open_there
            } else {
                column.open_here
            };
            // One that doesn't say what it counts has to hold such places in its other rows.
            let others = column.rows.saturating_sub(1);
            let is_place = !self.is_vague(*number) || column.fits > 0 && column.fits * 2 >= others;
            let is_place = is_place && !self.is_elsewhere(*number, answers);
            column.is_open = open * 2 > column.rows || column.rows > 0 && !is_place;
        }
        Columns(columns)
    }

    /// What is so for whole columns.
    pub(super) fn about(
        &self,
        sheet: &Sheet,
        (table, taken, address): (usize, columns::Columns, Option<[usize; 4]>),
        columns: &Columns,
        answers: &View<'_>,
    ) -> Vec<AboutColumn> {
        let header = taken.header;
        let of = |(number, holds): (usize, Holds)| {
            // The number where a place ends goes with the one where it starts.
            let mut numbers = self.columns.numbers.iter();
            let start = numbers.find(|start| start.end == Some(number));
            let at = start.map_or(number, |start| start.column);
            let column = columns.0.get(&at)?;
            let is_named_there = self.build(number) == Some(answers.other);
            let is = match (column.is_there, is_named_there) {
                // What was said before the lookup isn't said again.
                _ if holds == Holds::Open => return None,
                _ if column.is_other_finding() => About::OtherFindings,
                _ if holds != Holds::Place => return None,
                _ if column.is_open => About::Open,
                (true, false) => About::FitsOther,
                (false, true) => About::FitsThis,
                _ if address.is_some_and(|parts| parts.contains(&number)) => return None,
                _ => About::Compared,
            };
            let heading = shown(sheet.cell(header, number).trim());
            let headings = sheet.row(header).iter().map(|cell| shown(cell.trim()));
            Some(AboutColumn {
                is_repeated: headings.filter(|other| *other == heading).count() > 1,
                heading,
                number: number + 1,
                builds: (answers.assembly.to_owned(), answers.other),
                is,
                at: (table, at),
                is_taken: taken.has(number),
            })
        };
        self.columns.all().into_iter().filter_map(of).collect()
    }

    /// What the changes that other columns name say about a row.
    pub(super) fn own_notes(asked: &Asked, columns: &Columns) -> Vec<Note> {
        let is_about = |own: &&Own| {
            let column = columns.0.get(&own.column).copied().unwrap_or_default();
            !column.is_other_finding()
        };
        let own = asked.own.iter().filter(is_about);
        own.filter_map(|own| Some(own.note.clone()?.on(own.column)))
            .collect()
    }

    /// Note what the places of a row say about its answer, and the protein changes beside them or
    /// beside a DNA change. Returns the place that the service failed on, if it did, with its column,
    /// and whether a change in another column confirmed this answer.
    pub(super) fn compare_row(
        &self,
        asked: &Asked,
        result: &SearchResult,
        columns: &Columns,
        answers: &View<'_>,
    ) -> (Vec<Note>, Option<(usize, String)>, bool) {
        let here = places_of(result);
        let found = there(name_there(asked, result), result, answers);
        let failed = matches!(found, There::Failed);
        let is_waiting = matches!(found, There::Open) && answers.has_other;
        let there = match found {
            There::Is(places) => places,
            There::No | There::Failed | There::Open => Vec::new(),
        };
        let mut open = own_proteins(asked, result, [&here, &there], answers);
        let mut confirmed = compare_beside_dna(asked, result, columns, &mut open);
        for given in &asked.beside {
            let column = columns.0.get(&given.column).copied().unwrap_or_default();
            let first = given.places.first();
            let Some(first) = first.filter(|_| !column.is_other_finding()) else {
                continue;
            };
            let text = &first.text;
            let mut doubt = |text| {
                open.push(Note::doubt(Reason::OtherPlace, text).on(given.column));
                (std::mem::take(&mut open), None, false)
            };
            if let (false, Some(answer), Some(own)) = (
                given.is_on_chromosome(&here),
                here.first().and_then(|answer| answer.chromosome.as_ref()),
                &first.chromosome,
            ) {
                return doubt(format!(
                    "'{text}' is on chromosome {own}, and this answer is on chromosome {answer}."
                ));
            }
            if failed && self.needs_other(given, &here, answers) {
                return (open, Some((given.column, text.clone())), false);
            }
            if column.is_open {
                continue;
            }
            let fit = given.fit(&here, &there, answers);
            // The place's own build goes before that of its column.
            let is_there = match Given::on(first, &here, &there, answers) {
                On::There => true,
                On::Here => false,
                On::Unknown | On::Elsewhere => column.is_there,
            };
            let is_named = self.build(given.column).is_some();
            let (fits, elsewhere) = if is_there {
                (fit.there, fit.here)
            } else {
                (fit.here, fit.there)
            };
            let is_unsure = !is_there && !is_named && fit.there.is_none();
            match fits {
                Some(true) if asked.is_star => {
                    confirmed |= given
                        .check_star_places(&here, &there, is_there, is_waiting, answers, &mut open);
                }
                Some(true) => {}
                Some(false) if !is_unsure => {
                    let mut on = [(answers.assembly, &here), (answers.other, &there)];
                    if is_there {
                        on.reverse();
                    }
                    let [(build, places), (other, _)] = on;
                    let place = places.first().map_or("", |answer| &answer.text);
                    let fits = if elsewhere == Some(true) {
                        format!(" It fits {other}.")
                    } else {
                        String::new()
                    };
                    return doubt(format!(
                        "'{text}' isn't the place of this answer on {build}, which is {place}.{fits}"
                    ));
                }
                _ if is_waiting => {}
                _ => {
                    let text = format!("'{text}' wasn't compared with this answer.");
                    open.push(Note::says(Reason::NotCompared, text).on(given.column));
                }
            }
        }
        (open, None, confirmed)
    }
}

#[test]
fn qualified_accession_for_comparison() {
    for name in ["NM_004333.6(BRAF.1)", "NC_000007.14(NM_004333.6)"] {
        assert_eq!(base(name), "NM_004333");
        assert!(super::questions::is_transcript(name));
    }
}
