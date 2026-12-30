//! The counts and the notes about a whole file.

use super::super::filter::Answer;
use super::super::other_build::{Misfits, OtherAssembly, WrongBases};
use super::super::words::excerpt;
use super::super::{GnomadStatus, clinvar_month};
use super::outcome::{Outcome, Selection, is_filtered, is_not_carried};
use super::share::{Doubts, Shares};
use super::{
    AlleleValues, Cast, Column, FamilyTally, Header, NOTE_COLUMN, NearMiss, OtherRecord, Overruled,
    Person, RoleSource, Screened, Sought, listed,
};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::BTreeMap;

const CLASSIFICATIONS: [Column; 2] = [Column::ClinVar, Column::ClinVarTumor];
const LINES_NOTE: &str = "A variant keeps a line for each of its transcripts. Add matched to --columns to see which lines match the filter.";
/// How many classifications or reasons a note names.
const MOST_NAMED: usize = 5;

/// What happened to the rows and the alleles of a file.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Summary {
    /// The build that a person chose against the header.
    #[serde(skip_serializing_if = "Option::is_none")]
    read_as: Option<Overruled>,
    #[serde(skip_serializing_if = "Option::is_none")]
    filter_read_as: Option<String>,
    /// Everybody whose values were read because of a role, and who says so.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    people: Vec<Person>,
    #[serde(skip)]
    people_notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caller_somatic: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    family: Option<FamilyTally>,
    #[serde(skip)]
    shares: Vec<String>,
    /// The alleles where a share that the filter's answer hangs on is the caller's, because the file
    /// has no count of reads.
    #[serde(skip_serializing_if = "ShareDoubts::is_none")]
    share_from_the_caller: ShareDoubts,
    rows_read: usize,
    #[serde(flatten)]
    filtered: Option<Filtered>,
    alleles_looked_up: usize,
    alleles_not_looked_up: usize,
    #[serde(skip_serializing_if = "is_zero")]
    mitochondrial_rows_not_looked_up: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    mitochondrial_reason: Option<String>,
    alleles_refused: usize,
    /// Those that don't fit the build asked for but fit the other one. None if there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    other_assembly: Option<OtherAssembly>,
    /// Those whose bases are wrong for another reason. None if there are too few to tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    wrong_bases: Option<WrongBases>,
    #[serde(skip)]
    misfits: Misfits,
    #[serde(skip_serializing_if = "is_zero")]
    pub(super) faults: usize,
    /// A person's own notes that a table lacks, because the header doesn't name their field.
    #[serde(skip_serializing_if = "Option::is_none")]
    my_notes_left_out: Option<NotesLeftOut>,
    /// A warning was omitted from one or more printed lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings_left_out: Option<String>,
    /// The release that the header of an annotated VCF names.
    #[serde(skip)]
    clinvar: Option<String>,
    /// The first answer from another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    clinvar_changed: Option<ClinVarChanged>,
}

/// The service took another release of ClinVar after the header of the output was written.
#[derive(Clone, Debug, Serialize)]
pub struct ClinVarChanged {
    header: String,
    later: String,
    /// The same as a sentence.
    pub note: String,
}

/// A person's own notes that a table lacks, and how to see them.
#[derive(Clone, Debug, Serialize)]
pub struct NotesLeftOut {
    #[serde(skip)]
    pub(crate) first_row: usize,
    count: usize,
    /// The same as a sentence.
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize)]
struct Filtered {
    rows_kept: usize,
    rows_unknown: usize,
    alleles_matched: usize,
    /// Those that nobody could judge, also beside a match in a row that is kept.
    alleles_unknown: usize,
    /// How many of them there are for each reason.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    alleles_unknown_reasons: BTreeMap<&'static str, usize>,
    /// None when the alleles that the sample doesn't carry count too.
    #[serde(skip_serializing_if = "Option::is_none")]
    alleles_not_carried: Option<usize>,
    /// The file alone settled what the filter says about these, or a value is missing that no
    /// lookup could give.
    alleles_skipped_by_filter: usize,
    /// None when the filter names nothing of gnomAD.
    #[serde(skip_serializing_if = "Option::is_none")]
    alleles_in_gnomad: Option<InGnomad>,
    /// None when the filter names nothing of gnomAD.
    #[serde(skip_serializing_if = "Option::is_none")]
    gnomad_cannot_say: Option<CannotSay>,
    #[serde(skip_serializing_if = "ShareDoubts::is_none")]
    share_not_counted: ShareDoubts,
    /// None if there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    clinvar_elsewhere: Option<ClinVarElsewhere>,
    /// None when the filter names no ClinVar classification.
    #[serde(skip_serializing_if = "Option::is_none")]
    rows_with_related_clinvar: Option<usize>,
    /// Those classifications, and how many of the rows have each.
    #[serde(skip)]
    related_clinvar: BTreeMap<String, Related>,
    /// What the filter asks of `clinvar` and of `clinvar_tumor`, with `has`.
    #[serde(skip)]
    with_has: [String; 2],
    /// A lookup could still have ruled out one of the unknown alleles.
    #[serde(skip)]
    unknown_is_upper_limit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    sample_note: Option<String>,
    /// None when the filter names no gene, or when nothing was looked up.
    #[serde(skip_serializing_if = "Option::is_none")]
    genes_not_found: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transcripts_not_found: Option<Vec<String>>,
    /// None unless a table has lines for transcripts that may differ, and doesn't mark them.
    #[serde(skip_serializing_if = "Option::is_none")]
    lines_not_matching: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines_note: Option<&'static str>,
    /// The replies held only the transcripts that a person listed.
    #[serde(skip)]
    only_listed: bool,
}

/// What a filter says about the rows of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowCounts {
    /// Those that it keeps.
    pub kept: usize,
    /// Those that nobody could judge.
    pub unknown: usize,
    /// Those of `kept` where one of the family was read badly. None if the filter has none of the
    /// words about a family, or has `well_read`.
    pub not_well_read: Option<usize>,
    /// Those of `kept` where nothing says how well one of them was read. None as above.
    pub without_a_reading: Option<usize>,
}

/// What a filter left out although nobody could judge it. It is said to everybody, because without
/// it the results would pass for all that there are.
#[derive(Debug, Serialize)]
pub struct Unjudged<'a> {
    #[serde(skip_serializing_if = "is_zero")]
    rows_unknown: usize,
    #[serde(skip_serializing_if = "is_zero")]
    alleles_unknown: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    alleles_unknown_reasons: Option<&'a BTreeMap<&'static str, usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gnomad_cannot_say: Option<&'a CannotSay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    genes_not_found: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transcripts_not_found: Option<&'a [String]>,
    /// The same in sentences.
    #[serde(skip)]
    pub lines: Vec<String>,
}

/// The alleles that were looked up, by gnomAD's answer.
#[derive(Clone, Copy, Debug, Default, Serialize)]
struct InGnomad {
    seen: usize,
    zero: usize,
    not_seen: usize,
    not_covered: usize,
}

/// The alleles that meet the rest of the filter, but gnomAD can't tell how common they are, so the
/// filter doesn't take them.
#[derive(Clone, Debug, Serialize)]
struct CannotSay {
    alleles: usize,
    #[serde(skip)]
    mitochondrial: usize,
    #[serde(skip)]
    mitochondrial_rows: usize,
    /// A filter that finds them.
    filter: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    filter_finds_others: bool,
    /// How many there are for each reason.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    reasons: BTreeMap<String, usize>,
}

/// Alleles with a share that is in doubt, and the samples whose share it is.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ShareDoubts {
    #[serde(skip_serializing_if = "is_zero")]
    alleles: usize,
    #[serde(skip_serializing_if = "is_zero")]
    maybe: usize,
    /// Whose share it is.
    samples: Vec<String>,
    #[serde(skip)]
    shares: Shares,
}

impl ShareDoubts {
    fn is_none(&self) -> bool {
        self.alleles == 0 && self.maybe == 0
    }

    fn add(&mut self, (answer, shares): (Answer, Shares), names: &[String]) {
        match answer {
            Answer::Yes => self.alleles += 1,
            Answer::Unknown => self.maybe += 1,
            Answer::No => return,
        }
        if self.shares | shares != self.shares {
            self.shares |= shares;
            let picked = names
                .iter()
                .enumerate()
                .filter(|(i, _)| self.shares & 1 << i != 0);
            self.samples = picked.map(|(_, name)| name.clone()).collect();
        }
    }

    fn place(&self) -> String {
        match listed(&self.samples) {
            names if names.is_empty() => names,
            names => format!(" in {names}"),
        }
    }

    /// As a sentence for shares that nobody counted.
    pub fn line(&self) -> String {
        let (n, m, place) = (self.alleles, self.maybe, self.place());
        let (total, them) = (n + m, plural(n + m, "it", "them"));
        let passed = plural(total, "allele", "alleles");
        let which = plural(total, "whether it was", "which were");
        let tail = match (n, m) {
            (_, 0) => {
                format!(" and the filter left {them} out. Add --left-out-by-share to see {them}.")
            }
            (0, _) => format!(
                " and the filter may have left {them} out. Add --left-out-by-share to look {them} up and see {which}."
            ),
            _ => format!(
                ". The filter left out {n}, and may have left out {m} more. Add --left-out-by-share to look up the rest and see which the filter left out."
            ),
        };
        format!(
            "The caller found and passed {total} {passed}, but the file counts no read for {them}{place}, so allele_fraction is 0{tail}"
        )
    }

    fn caller_line(&self) -> String {
        let (n, m, place) = (self.alleles, self.maybe, self.place());
        let total = n + m;
        let head = format!(
            "For {total} {} the file has no count of reads{place}",
            plural(total, "allele", "alleles")
        );
        match (n, m) {
            (_, 0) => format!("{head}, so allele_fraction is the caller's own share there."),
            (0, _) => format!("{head}; the filter may go by the caller's own share there."),
            _ => format!(
                "{head}. For {n} the filter goes by the caller's own share, and for {m} more it may."
            ),
        }
    }
}

/// Rows that the filter leaves out because ClinVar has their variant only in another record.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ClinVarElsewhere {
    #[serde(skip_serializing_if = "is_zero")]
    only_together: usize,
    #[serde(skip_serializing_if = "is_zero")]
    as_haplotype: usize,
}

impl ClinVarElsewhere {
    /// The same as a line.
    pub fn line(&self) -> String {
        let (together, haplotype) = (self.only_together, self.as_haplotype);
        let where_to = match (together, haplotype) {
            (_, 0) => "together with others".to_owned(),
            (0, _) => "as a haplotype".to_owned(),
            _ => format!(
                "in another record: {together} together with others and {haplotype} as a haplotype"
            ),
        };
        let rows = together + haplotype;
        format!(
            "{rows} {} in ClinVar only {where_to}. {}.",
            plural(rows, "row left out is", "rows left out are"),
            plural(
                rows,
                "It has no classification of its own",
                "They have no classification of their own"
            )
        )
    }
}

/// Rows that were left out with the same classification.
#[derive(Clone, Debug, Default)]
struct Related {
    rows: usize,
    /// The field, if `has` would find the classification.
    has: Option<Column>,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl Summary {
    /// `only_listed` means that the replies hold only the transcripts that a person listed.
    pub fn new(selection: Option<&Selection>, only_listed: bool) -> Self {
        let filter = selection.map(|rows| &rows.filter);
        let reading = filter.and_then(|filter| filter.filter().reading());
        Self {
            filter_read_as: reading.map(|line| line.replace(char::is_control, " ")),
            filtered: filter.map(|filter| Filtered {
                alleles_not_carried: (filter.only_carried() && !filter.is_left_out_by_share())
                    .then_some(0),
                rows_with_related_clinvar: filter.reads_classifications().then_some(0),
                alleles_in_gnomad: filter
                    .filter()
                    .names(&Column::is_frequency)
                    .then(InGnomad::default),
                gnomad_cannot_say: filter.finds_unsaid().map(|(line, finds_others)| CannotSay {
                    alleles: 0,
                    mitochondrial: 0,
                    mitochondrial_rows: 0,
                    filter: line.to_owned(),
                    filter_finds_others: finds_others,
                    reasons: BTreeMap::new(),
                }),
                share_not_counted: ShareDoubts::default(),
                with_has: CLASSIFICATIONS
                    .map(|column| filter.filter().with_has(column, column.name())),
                sample_note: selection.and_then(|rows| rows.sample_note.clone()),
                only_listed,
                ..Filtered::default()
            }),
            ..Self::default()
        }
    }

    /// Say whose values were read.
    pub fn read_from(&mut self, cast: &Cast) {
        self.people = cast.people().to_vec();
        self.people_notes = cast.notes().to_vec();
        self.caller_somatic = cast.caller_note;
    }

    /// Say as which build the file is read, if its header says otherwise.
    pub fn read_as(&mut self, header: &Header) {
        self.read_as = header.overruled().cloned();
    }

    /// Count whether the bases of a row are the reference's, from what came of its alleles.
    pub fn compare_row<'a>(&mut self, outcomes: impl IntoIterator<Item = &'a Outcome>) {
        let sent = outcomes
            .into_iter()
            .filter(|outcome| !matches!(outcome, Outcome::NotLookedUp { .. }));
        self.misfits.see_row(sent.map(Outcome::problem));
    }

    /// Say how many of the variants looked up so far don't fit the build, and what helps in a file
    /// with this header.
    pub fn compare_builds(&mut self, header: &Header) {
        let option = |build: &str| header.option_for(build);
        self.other_assembly = self.misfits.other_assembly("file", option);
        self.wrong_bases = self.misfits.wrong_bases("file");
    }

    /// Those that fit only the other build, if there are any.
    pub fn other_assembly(&self) -> Option<&OtherAssembly> {
        self.other_assembly.as_ref()
    }

    /// Those whose bases are wrong for another reason, if there are enough to tell.
    pub fn wrong_bases(&self) -> Option<&WrongBases> {
        self.wrong_bases.as_ref()
    }

    /// Whether too many bases are wrong to take the answers for a result.
    pub fn has_too_many_misfits(&self) -> bool {
        self.misfits.fails()
    }

    /// Whether a person overruled the header.
    pub fn overruled(&self) -> Option<&Overruled> {
        self.read_as.as_ref()
    }

    /// Count these in place of what was looked up for the filter.
    pub fn count_misfits(&mut self, misfits: Misfits) {
        self.misfits = misfits;
    }

    /// Count what a child has from its parents, as [`Cast::family`] says, and the alleles that
    /// have one of the [`Cast::shares`] in doubt.
    pub fn count_people(&mut self, family: Option<FamilyTally>, shares: Vec<String>) {
        (self.family, self.shares) = (family, shares);
    }

    /// Whether [`Summary::see_people`] has something to count.
    pub fn counts_people(&self) -> bool {
        self.family.is_some()
    }

    /// Look at a row that was read, with the values of the chosen sample.
    pub fn see_people<'a, A: AlleleValues<'a>>(&mut self, alleles: impl Iterator<Item = A>) {
        if let Some(family) = &mut self.family {
            family.see(alleles);
        }
    }

    /// Look at a row that is kept, by the alleles that keep it. `answers` holds the filter's.
    pub fn family_kept<'a, A: AlleleValues<'a>>(
        &mut self,
        selection: &Selection,
        alleles: impl Iterator<Item = A>,
        answers: &[Answer],
    ) {
        if let Some(family) = &mut self.family {
            let kept = alleles
                .zip(answers)
                .filter(|(_, answer)| selection.lets_through((**answer).into()));
            family.keep(kept.map(|(allele, _)| allele));
        }
    }

    /// How many rows the filter keeps, and what somebody who reads that number should know. All
    /// zero without a filter.
    pub fn row_counts(&self) -> RowCounts {
        let of = self.filtered.as_ref();
        let read = self.family.as_ref().and_then(FamilyTally::badly_read);
        RowCounts {
            kept: of.map_or(0, |of| of.rows_kept),
            unknown: of.map_or(0, |of| of.rows_unknown),
            not_well_read: read.map(|(badly, _)| badly),
            without_a_reading: read.map(|(_, untold)| untold),
        }
    }

    /// Those whom only the header names, each with a sentence. Nobody typed them, so whoever asks
    /// has to hear of them.
    pub fn chosen_by_header(&self) -> impl Iterator<Item = (&Person, &str)> {
        let notes = self.people_notes.iter().map(String::as_str);
        let people = self.people.iter().zip(notes);
        people.filter(|(person, _)| person.source == RoleSource::Header)
    }

    /// A table lacks this many more of a person's own notes. `is_new` says that those before were
    /// no notes.
    pub fn leave_out_notes(&mut self, row: usize, count: usize, is_new: bool) {
        let before = self.my_notes_left_out.as_ref().filter(|_| !is_new);
        let count = before.map_or(0, |before| before.count) + count;
        self.my_notes_left_out = (count > 0).then(|| NotesLeftOut {
            first_row: before.map_or(row, |before| before.first_row),
            count,
            note: format!(
                "{count} of your own notes {} in this table, because the header of the file doesn't name their field. Add {NOTE_COLUMN} to --columns to see {}.",
                plural(count, "isn't", "aren't"),
                plural(count, "it", "them")
            ),
        });
    }

    /// How many a table lacks, and how to see them.
    pub fn notes_left_out(&self) -> Option<&NotesLeftOut> {
        self.my_notes_left_out.as_ref()
    }

    /// Say once what was omitted from a table of chosen columns.
    pub fn leave_out_warnings(&mut self, (count, example): (usize, String), columns: &[String]) {
        if count > 0 {
            let rows = plural(count, "row has", "rows have");
            let example = super::super::cells::escaped(&example);
            let columns = columns.join(",");
            self.warnings_left_out = Some(format!(
                "{count} {rows} warnings. Use --columns {columns},warnings to see them. One example is {example}"
            ));
        }
    }

    /// An annotated VCF gets an answer from this release of ClinVar. Its header names the first.
    pub fn see_clinvar(&mut self, release: &str) {
        let first = self.clinvar.get_or_insert_with(|| release.to_owned());
        if first != release && self.clinvar_changed.is_none() {
            let (header, later) = (clinvar_month(first), clinvar_month(release));
            self.clinvar_changed = Some(ClinVarChanged {
                note: format!(
                    "The header of the output says ClinVar {header}, but later answers are from ClinVar {later}, because the service changed its data meanwhile. Run this again to have one release."
                ),
                header: first.clone(),
                later: release.to_owned(),
            });
        }
    }

    /// The release that the header has to name, if one is known.
    pub fn clinvar(&self) -> Option<&str> {
        self.clinvar.as_deref()
    }

    /// The alleles that the filter leaves out because nobody counted their share.
    pub fn share_not_counted(&self) -> Option<&ShareDoubts> {
        let counts = &self.filtered.as_ref()?.share_not_counted;
        (!counts.is_none()).then_some(counts)
    }

    /// Whether later answers are from another release than the header names.
    pub fn clinvar_changed(&self) -> Option<&ClinVarChanged> {
        self.clinvar_changed.as_ref()
    }

    /// The output is a table whose lines may differ in the filter's answer without saying so.
    pub fn count_lines(&mut self) {
        if let Some(counts) = &mut self.filtered {
            counts.lines_not_matching = Some(0);
        }
    }

    /// Count the lines that a table has for an allele, by the answer for each.
    pub fn lines_written(&mut self, own: &[Answer]) {
        if let Some(counts) = &mut self.filtered
            && let Some(lines) = &mut counts.lines_not_matching
        {
            *lines += own.iter().filter(|answer| **answer == Answer::No).count();
            counts.lines_note = (*lines > 0).then_some(LINES_NOTE);
        }
    }

    /// How many rows were read.
    pub fn rows_read(&self) -> usize {
        self.rows_read
    }

    /// How many alleles the service refused.
    pub fn refused(&self) -> usize {
        self.alleles_refused
    }

    /// How many alleles have no answer because the service failed.
    pub fn faults(&self) -> usize {
        self.faults
    }

    /// What the filter left out unjudged, if there is something. `hides_unknown` says that rows
    /// which nobody can judge are among it.
    pub fn unjudged(&self, hides_unknown: bool) -> Option<Unjudged<'_>> {
        let of = self.filtered.as_ref()?;
        let hidden = |count: usize| if hides_unknown { count } else { 0 };
        let (rows, alleles) = (hidden(of.rows_unknown), hidden(of.alleles_unknown));
        let mut lines = Vec::new();
        if rows > 0 {
            let (were, them) = (
                plural(rows, "row was", "rows were"),
                plural(rows, "it", "they"),
            );
            lines.push(format!(
                "{rows} {were} left out because {them} couldn't be judged."
            ));
        }
        lines.extend(of.unknown_note(hides_unknown).filter(|_| alleles > 0));
        let mut lines = vec![lines.join(" ")];
        let unsaid = of.gnomad_cannot_say.as_ref();
        let unsaid = unsaid.filter(|unsaid| hidden(unsaid.alleles) > 0);
        lines.extend(unsaid.and_then(|unsaid| unsaid.note(hides_unknown)));
        lines.extend(of.not_found_notes(self.alleles_refused + self.faults));
        lines.retain(|line| !line.is_empty());
        if lines.is_empty() {
            return None;
        }
        Some(Unjudged {
            rows_unknown: rows,
            alleles_unknown: alleles,
            alleles_unknown_reasons: (alleles > 0).then_some(&of.alleles_unknown_reasons),
            gnomad_cannot_say: unsaid,
            genes_not_found: of
                .genes_not_found
                .as_deref()
                .filter(|names| !names.is_empty()),
            transcripts_not_found: of
                .transcripts_not_found
                .as_deref()
                .filter(|names| !names.is_empty()),
            lines,
        })
    }

    /// Count a row, with what the file says about its alleles if there is a filter.
    pub fn read(&mut self, screened: Option<&[Screened]>) {
        self.rows_read += 1;
        if let Some(screened) = screened
            && let Some(counts) = &mut self.filtered
            && let Some(not_carried) = &mut counts.alleles_not_carried
        {
            *not_carried += screened.iter().filter(|allele| allele.not_carried).count();
        }
    }

    /// Count what the filter says about the row and its alleles, and say whether it keeps the row.
    /// `outcomes` holds what came of each allele's lookup, or nothing if none was tried.
    pub fn keeps<'o>(
        &mut self,
        selection: &Selection,
        screened: &[Screened],
        answers: &[Answer],
        outcomes: impl IntoIterator<Item = &'o Outcome>,
    ) -> bool {
        let answer = Answer::any(answers.iter().copied());
        let keeps = selection.lets_through(answer.into());
        let Some(counts) = &mut self.filtered else {
            return keeps;
        };
        counts.rows_unknown += usize::from(answer == Answer::Unknown);
        let mut outcomes = outcomes.into_iter();
        for (answer, allele) in answers.iter().zip(screened) {
            let outcome = outcomes.next();
            if allele.doubts != Doubts::NONE {
                let names = &self.shares;
                self.share_from_the_caller.add(allele.doubts.stated, names);
                if selection.filter.pairs.is_none() {
                    counts.share_not_counted.add(allele.doubts.uncounted, names);
                }
            }
            match answer {
                Answer::Yes => counts.alleles_matched += 1,
                Answer::Unknown => {
                    counts.alleles_unknown += 1;
                    let why = selection.why_unknown(*allele, outcome);
                    *counts.alleles_unknown_reasons.entry(why).or_default() += 1;
                    counts.unknown_is_upper_limit |=
                        allele.outlook.settled().is_none() && !selection.considers(allele.outlook);
                }
                Answer::No => {}
            }
        }
        counts.rows_kept += usize::from(keeps);
        keeps
    }

    /// Count a row that is left out because nothing a lookup could say would keep it.
    pub fn leave_out(&mut self, selection: &Selection, screened: &[Screened]) {
        let settled = |allele: &Screened| allele.outlook.settled().unwrap_or(Answer::Unknown);
        let answers: Vec<_> = screened.iter().map(settled).collect();
        self.keeps(selection, screened, &answers, []);
        if let Some(counts) = &mut self.filtered {
            // Those that the sample doesn't carry have a count of their own.
            let skipped = screened.iter().filter(|allele| !allele.not_carried);
            counts.alleles_skipped_by_filter += skipped.count();
        }
    }

    /// Count a row that is left out although it has a classification close to one that the filter
    /// asks for.
    pub fn near_miss(&mut self, near: NearMiss<'_>) {
        if let Some(counts) = &mut self.filtered
            && let Some(rows) = &mut counts.rows_with_related_clinvar
        {
            *rows += 1;
            let related = counts.related_clinvar.entry(near.text.to_owned());
            let related = related.or_default();
            related.rows += 1;
            if near.by_term {
                related.has = Some(near.column);
            }
        }
    }

    /// Count a row that is left out although ClinVar has its variant in another record.
    pub fn in_other_record(&mut self, found: OtherRecord) {
        if let Some(counts) = &mut self.filtered {
            let counts = counts.clinvar_elsewhere.get_or_insert_default();
            *match found {
                OtherRecord::Together => &mut counts.only_together,
                OtherRecord::Haplotype => &mut counts.as_haplotype,
            } += 1;
        }
    }

    /// The rows that a filter left out for that.
    pub fn clinvar_elsewhere(&self) -> Option<&ClinVarElsewhere> {
        self.filtered.as_ref()?.clinvar_elsewhere.as_ref()
    }

    /// Both readers visit all the alleles of a row together. Count that row only once.
    pub(super) fn unsaid_on(
        &mut self,
        reason: &str,
        answer: Answer,
        chrom: &str,
        counted: &mut bool,
    ) {
        self.unsaid(reason, answer);
        if answer != Answer::Yes
            && super::columns::chromosome(chrom) == "MT"
            && let Some(counts) = self
                .filtered
                .as_mut()
                .and_then(|of| of.gnomad_cannot_say.as_mut())
        {
            counts.mitochondrial += 1;
            counts.mitochondrial_rows += usize::from(!*counted);
            *counted = true;
        }
    }

    /// Count an allele that meets the rest of the filter, but for this reason gnomAD can't tell how
    /// common it is. `answer` is what the filter says about it.
    pub fn unsaid(&mut self, reason: &str, answer: Answer) {
        let counts = self.filtered.as_mut();
        let Some(counts) = counts.and_then(|counts| counts.gnomad_cannot_say.as_mut()) else {
            return;
        };
        if answer == Answer::Yes {
            // Another condition took it, or it was asked for.
            counts.filter_finds_others = true;
        } else {
            counts.alleles += 1;
            *counts.reasons.entry(reason.to_owned()).or_default() += 1;
        }
    }

    /// Count an allele that isn't looked up, for this reason.
    pub fn skip(&mut self, reason: &str) {
        match &mut self.filtered {
            // `read` has counted it.
            _ if is_not_carried(reason) => {}
            Some(counts) if is_filtered(reason) => counts.alleles_skipped_by_filter += 1,
            _ => self.alleles_not_looked_up += 1,
        }
    }

    /// Why no allele of a row on `chrom` can be looked up, if its mitochondrial sequence may be
    /// another one. Counts the row.
    pub fn mitochondrial_skip(
        &mut self,
        header: &Header,
        chrom: &str,
        assembly: &str,
    ) -> Option<&'static str> {
        let reason = header.mitochondrial_skip(chrom, assembly)?;
        self.mitochondrial_rows_not_looked_up += 1;
        self.mitochondrial_reason.get_or_insert_with(|| {
            if header.has_wrong_lengths() {
                "on GRCh37, chrM can mean an older sequence. Call it MT if the file uses NC_012920.1.".to_owned()
            } else if let Some(length) = header.mitochondrial_length() {
                let mut bases = length.to_string();
                let digits = bases.len();
                for offset in (3..digits).step_by(3) {
                    bases.insert(digits - offset, ',');
                }
                format!("chrM in this file is {bases} bases, not NC_012920.1.")
            } else {
                "on GRCh37, chrM can mean an older sequence. Add ##contig=<ID=chrM,length=16569> if the file uses NC_012920.1.".to_owned()
            }
        });
        Some(reason)
    }

    /// Count an allele that was sent.
    pub fn looked_up(&mut self, outcome: &Outcome) {
        self.alleles_looked_up += 1;
        if let Some(gnomad) = outcome.reply().and_then(|reply| reply.gnomad.as_deref())
            && let Some(counts) = &mut self.filtered
            && let Some(counts) = &mut counts.alleles_in_gnomad
        {
            *match gnomad.status {
                GnomadStatus::Seen => &mut counts.seen,
                GnomadStatus::Zero => &mut counts.zero,
                GnomadStatus::NotSeen => &mut counts.not_seen,
                GnomadStatus::NotCovered => &mut counts.not_covered,
            } += 1;
        }
        if let Some(error) = outcome.problem() {
            if error.is_row_fault() {
                self.faults += 1;
            } else {
                self.alleles_refused += 1;
            }
        }
    }

    /// Note the genes and transcripts that no reply held.
    pub fn not_found(&mut self, sought: &Sought) {
        if let Some(counts) = &mut self.filtered {
            counts.genes_not_found = sought.genes().map(<[_]>::to_vec);
            counts.transcripts_not_found = sought.transcripts().map(<[_]>::to_vec);
        }
    }

    /// The same for a person, one line for each thing to say.
    pub fn lines(&self, looks_up: bool, hides_unknown: bool) -> Vec<String> {
        let mut lines = Vec::new();
        lines.extend(self.read_as.as_ref().map(Overruled::note));
        if let Some(reading) = &self.filter_read_as {
            lines.push(format!("Filter read as: {reading}"));
        }
        if !self.people_notes.is_empty() {
            lines.push(self.people_notes.join(" "));
        }
        lines.extend(self.caller_somatic.map(str::to_owned));
        lines.push(self.counts(looks_up, hides_unknown));
        lines.extend(self.other_assembly.as_ref().map(OtherAssembly::line));
        lines.extend(self.wrong_bases.as_ref().map(|wrong| wrong.note.clone()));
        lines.extend(self.notes_left_out().map(|left| left.note.clone()));
        lines.extend(self.warnings_left_out.clone());
        lines.extend(self.clinvar_changed().map(|changed| changed.note.clone()));
        lines.extend(self.family.iter().flat_map(FamilyTally::lines));
        if !self.share_from_the_caller.is_none() {
            lines.push(self.share_from_the_caller.caller_line());
        }
        lines.extend(self.share_not_counted().map(ShareDoubts::line));
        if let Some(reason) = &self.mitochondrial_reason {
            let count = self.mitochondrial_rows_not_looked_up;
            let noun = plural(count, "row", "rows");
            lines.push(format!(
                "{count} mitochondrial {noun} not looked up: {reason}"
            ));
        }
        if let Some(filtered) = &self.filtered {
            filtered.notes(
                self.alleles_refused + self.faults,
                hides_unknown,
                &mut lines,
            );
        }
        lines
    }

    fn counts(&self, looks_up: bool, hides_unknown: bool) -> String {
        let rows = self.rows_read;
        let mut line = format!("{rows} {} read", plural(rows, "row", "rows"));
        if let Some(filtered) = &self.filtered {
            let (kept, unknown) = (filtered.rows_kept, filtered.rows_unknown);
            line += &if hides_unknown {
                let left_out = rows - kept - unknown;
                format!(", {kept} kept, {left_out} left out, {unknown} unknown")
            } else {
                let left_out = rows - kept;
                format!(", {kept} kept ({unknown} of them unknown), {left_out} left out")
            };
            let matched = filtered.alleles_matched;
            let verb = plural(matched, "allele matches", "alleles match");
            line += &format!(", {matched} {verb}");
        }
        if looks_up {
            let alleles = self.alleles_looked_up;
            let counts = self.filtered.as_ref();
            let skipped = match counts.map_or(0, |counts| counts.alleles_skipped_by_filter) {
                0 => String::new(),
                count => format!(", {count} skipped because of the filter"),
            };
            line += &format!(
                ", {alleles} {} looked up{skipped}, {} not looked up, {} refused",
                plural(alleles, "allele", "alleles"),
                self.alleles_not_looked_up,
                self.alleles_refused
            );
        }
        if self.faults > 0 {
            line += &format!(", {} service fault(s)", self.faults);
        }
        line
    }
}

impl InGnomad {
    /// What a filter by frequency takes for a 0.
    fn note(&self) -> Option<String> {
        let not_seen = self.not_seen;
        (not_seen > 0).then(|| {
            format!(
                "gnomAD never saw {not_seen} of the alleles looked up, which {} as a frequency of 0. gnomad = not_seen {}.",
                plural(not_seen, "counts", "count"),
                plural(not_seen, "finds it", "finds them")
            )
        })
    }
}

impl CannotSay {
    fn note(&self, hides_unknown: bool) -> Option<String> {
        let alleles = self.alleles;
        if alleles == 0 {
            return None;
        }
        let them = plural(alleles, "it", "them");
        let so = if hides_unknown {
            format!(", so the filter left {them} out")
        } else {
            String::new()
        };
        let others = if self.filter_finds_others {
            ", and others too"
        } else {
            ""
        };
        let mt = self.mitochondrial;
        let rows = self.mitochondrial_rows;
        let apart = if mt == 0 {
            String::new()
        } else {
            format!(
                " {mt} {} mitochondrial ({rows} {}).",
                plural(mt, "is", "are"),
                plural(rows, "row", "rows")
            )
        };
        Some(format!(
            "gnomAD can't say how common {alleles} of the alleles looked up {}{so}.{apart} {} finds {them}{others}. {}.",
            plural(alleles, "is", "are"),
            self.filter,
            self.why()
        ))
    }

    /// The reasons, the most frequent first.
    fn why(&self) -> String {
        let label = plural(self.reasons.len(), "Reason", "Reasons");
        format!("{label}: {}", by_count(&self.reasons))
    }
}

/// The reasons, the most frequent first, with their counts if there are several.
fn by_count(reasons: &BTreeMap<impl AsRef<str>, usize>) -> String {
    let mut reasons: Vec<_> = reasons.iter().collect();
    if let [(reason, _)] = reasons[..] {
        return excerpt(reason.as_ref()).to_string();
    }
    reasons.sort_by_key(|(_, alleles)| Reverse(**alleles));
    let named = reasons.iter().take(MOST_NAMED);
    let mut named: Vec<_> = named
        .map(|(reason, alleles)| format!("{} ({alleles})", excerpt(reason.as_ref())))
        .collect();
    let others = reasons.iter().skip(MOST_NAMED);
    let others: usize = others.map(|(_, alleles)| **alleles).sum();
    if others > 0 {
        named.push(format!("others ({others})"));
    }
    named.join(", ")
}

impl Filtered {
    /// How many alleles nobody could judge, and why.
    fn unknown_note(&self, hides_unknown: bool) -> Option<String> {
        let unknown = self.alleles_unknown;
        (unknown > 0).then(|| {
            let advice = if !hides_unknown {
                String::new()
            } else if self.unknown_is_upper_limit {
                " That is an upper limit, because not every allele was looked up. Add --keep-unknown to look them all up and see those that are left.".to_owned()
            } else {
                let them = plural(unknown, "it", "them all");
                format!(" Add --keep-unknown to see {them}.")
            };
            format!(
                "{unknown} {} couldn't be judged: {}.{advice}",
                plural(unknown, "allele", "alleles"),
                by_count(&self.alleles_unknown_reasons)
            )
        })
    }

    /// The genes and the transcripts of the filter that no lookup found.
    fn not_found_notes(&self, failed: usize) -> impl Iterator<Item = String> {
        let place = if self.only_listed {
            " on the transcripts that --transcripts lists"
        } else {
            ""
        };
        let genes = self.genes_not_found.as_deref();
        let genes = not_found(("gene", "spelling"), genes, place, failed);
        let transcripts = self.transcripts_not_found.as_deref();
        let what = ("transcript", "spelling and the version");
        genes
            .into_iter()
            .chain(not_found(what, transcripts, "", failed))
    }

    fn notes(&self, failed: usize, hides_unknown: bool, lines: &mut Vec<String>) {
        lines.extend(self.unknown_note(hides_unknown));
        let not_carried = self.alleles_not_carried.unwrap_or_default();
        if not_carried > 0 {
            lines.push(format!(
                "{not_carried} alternate {} left out because the sample doesn't carry {}.",
                plural(not_carried, "allele", "alleles"),
                plural(not_carried, "it", "them")
            ));
        }
        lines.extend(self.related_note());
        let elsewhere = self.clinvar_elsewhere.as_ref();
        lines.extend(elsewhere.map(ClinVarElsewhere::line));
        let unsaid = self.gnomad_cannot_say.as_ref();
        lines.extend(unsaid.and_then(|unsaid| unsaid.note(hides_unknown)));
        lines.extend(self.alleles_in_gnomad.as_ref().and_then(InGnomad::note));
        lines.extend(self.sample_note.clone());
        if let Some(note) = self.lines_note {
            let count = self.lines_not_matching.unwrap_or_default();
            let what = plural(
                count,
                "line of the table doesn't",
                "lines of the table don't",
            );
            lines.push(format!("{count} {what} match the filter. {note}"));
        }
        lines.extend(self.not_found_notes(failed));
    }

    /// How many rows were left out with a related classification, and how to see them.
    fn related_note(&self) -> Option<String> {
        let related = self.rows_with_related_clinvar.filter(|rows| *rows > 0)?;
        let mut texts: Vec<_> = self.related_clinvar.iter().collect();
        texts.sort_by_cached_key(|(text, _)| Column::ClinVar.place_in_list(text));
        let by_term = texts.iter().filter(|(_, related)| related.has.is_some());
        let by_term: usize = by_term.map(|(_, related)| related.rows).sum();
        let them = plural(related, "it", "them");
        let add = format!(
            "Add {} to the filter to see {them}.",
            plural(texts.len(), "it", "them")
        );
        let is_found = |column| texts.iter().any(|(_, related)| related.has == Some(column));
        let examples = CLASSIFICATIONS.into_iter().zip(&self.with_has);
        let examples = examples.filter(|(column, _)| is_found(*column));
        let examples: Vec<_> = examples.map(|(_, example)| example.as_str()).collect();
        let write = format!(
            "write has in place of = or in, as in {}.",
            examples.join(", and as in ")
        );
        let advice = match by_term {
            0 => add,
            _ if by_term == related => format!("To see {them}, {write}"),
            _ => format!("{add} For {by_term} of them, {write}"),
        };
        Some(format!(
            "{related} {} left out with a related ClinVar classification{}. {advice}",
            plural(related, "row was", "rows were"),
            related_texts(&texts)
        ))
    }
}

/// The related classifications, which run from pathogenic to benign, each with its count if there
/// are several.
fn related_texts(texts: &[(&String, &Related)]) -> String {
    if let [(text, _)] = texts {
        return format!(", \"{}\"", excerpt(text));
    }
    let named = texts.iter().take(MOST_NAMED);
    let mut named: Vec<_> = named
        .map(|(text, related)| format!("{} \"{}\"", related.rows, excerpt(text)))
        .collect();
    let others: usize = texts
        .iter()
        .skip(MOST_NAMED)
        .map(|(_, related)| related.rows)
        .sum();
    if others > 0 {
        named.push(format!("{others} with others"));
    }
    format!(": {}", named.join(", "))
}

/// The names that no lookup found, which is no proof that they are wrong.
fn not_found(
    (noun, check): (&str, &str),
    names: Option<&[String]>,
    place: &str,
    failed: usize,
) -> Option<String> {
    let names = names.filter(|names| !names.is_empty())?;
    let ending = if names.len() == 1 { "" } else { "s" };
    let mut line = format!(
        "No lookup found the {noun}{ending} {}{place}. Check the {check}. A {noun} without a variant among those looked up gives the same result.",
        listed(names)
    );
    if failed > 0 {
        let lookups = plural(failed, "lookup was", "lookups were");
        line +=
            &format!(" {failed} {lookups} refused or failed, and the {noun}{ending} may be there.");
    }
    Some(line)
}

fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}
