//! Variants that don't fit the genome build asked for, but fit the other one.

use super::Problem;
use serde::Serialize;

/// The builds that a file or a list can be on.
const BUILDS: [&str; 2] = ["GRCh37", "GRCh38"];
/// One misfit in this many variants is enough to doubt the whole file or list. The reasons for this
/// and the next number are in docs/decisions/when-does-a-file-seem-to-be-on-the-other-build.md.
const ENOUGH: usize = 4;
/// Fewer than this are a few odd rows, even in a tiny file.
const FAILS: usize = 3;
/// Fewer misfits than this can all fit the other build by chance.
const SURE: usize = 5;
const CHECK: &str =
    "Check whether the bases are from the gene's other strand, or REF and ALT are swapped.";

/// The build with this name.
pub(super) fn named(name: &str) -> Option<&'static str> {
    BUILDS.into_iter().find(|build| *build == name)
}

/// The one of the two that `build` isn't.
pub(super) fn other_than(build: &str) -> &'static str {
    let [older, newer] = BUILDS;
    if build == newer { older } else { newer }
}

impl Problem {
    fn detail(&self, name: &str) -> Option<&str> {
        self.details.as_ref()?.get(name)?.as_str()
    }

    /// The other genome build, if the service says that the refused variant fits there. A single
    /// base fits by chance in about one of four places.
    pub fn fits_assembly(&self) -> Option<&'static str> {
        // A change on a transcript can also be refused because only the other build can place it.
        // Its bases are right, so it says nothing about the build of a file or a list.
        let is_misfit = self.code == "reference_mismatch";
        named(self.detail("matching_assembly").filter(|_| is_misfit)?)
    }

    /// The name to send to the other build, and that build, if only the details say it.
    fn unsaid_name(&self) -> Option<String> {
        let build = named(self.detail("matching_assembly")?)?;
        let name = self.detail("matching_name")?;
        let is_said = self.message.contains(name);
        (!is_said).then(|| format!(" Send `{name}` with assembly {build}."))
    }

    /// Say in the message what only the details said.
    pub(super) fn name_fitting_assembly(&mut self) {
        let more = match self.fits_assembly() {
            Some(build) if self.message.contains(build) => None,
            Some(build) => Some(format!(
                " It fits {build}. If you mean {build}, ask for that build."
            )),
            None => self.unsaid_name(),
        };
        let message = &mut self.message;
        let Some(more) = more.filter(|_| !message.trim().is_empty()) else {
            return;
        };
        if !message.ends_with(['.', '?', '!']) {
            message.push('.');
        }
        *message += &more;
    }
}

/// The build that a variant's bases fit, from best to worst.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Asked,
    Other(&'static str),
    Neither,
}

impl Fit {
    fn of(refusal: Option<&Problem>) -> Option<Self> {
        let Some(refusal) = refusal else {
            return Some(Self::Asked);
        };
        let other = refusal.fits_assembly().map(Self::Other);
        other.or_else(|| (refusal.code == "reference_mismatch").then_some(Self::Neither))
    }
}

/// Counts the variants whose written bases aren't the reference's.
#[derive(Clone, Copy, Debug, Default)]
pub struct Misfits {
    compared: usize,
    /// The other build, once a variant fits there.
    assembly: Option<&'static str>,
    fit_other: usize,
    fit_neither: usize,
}

/// Variants that fit the other build. The command, its lists and a web page all have it from here.
#[derive(Clone, Debug, Serialize)]
pub struct OtherAssembly {
    /// The build that they fit.
    pub assembly: &'static str,
    /// How many don't fit the build asked for but fit this one.
    pub misfits: usize,
    /// How many were compared with the reference so far. A row of a file counts once, however many
    /// alleles it has.
    pub compared: usize,
    /// Whether the whole file or list seems to be on that build.
    pub likely: bool,
    /// The same as a sentence.
    pub note: String,
    /// The option of the command that asks for that build.
    pub add: String,
    #[serde(skip)]
    advice: String,
}

/// Variants whose bases are wrong for another reason than the build.
#[derive(Clone, Debug, Serialize)]
pub struct WrongBases {
    /// How many don't fit the build asked for.
    pub misfits: usize,
    /// How many of them don't fit the other one either. None if the service may not have it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_neither: Option<usize>,
    /// How many were compared with the reference so far.
    pub compared: usize,
    /// The same as a sentence, and what to check.
    pub note: String,
}

impl Misfits {
    /// Count a variant that has an answer, or the reason why it was refused.
    pub fn see(&mut self, refusal: Option<&Problem>) {
        self.see_row([refusal]);
    }

    /// The same for what came of the alleles of a row. They share one REF, so they count once, and
    /// the row is as wrong as its worst allele. One that was refused for anything but its bases
    /// says nothing.
    pub fn see_row<'a>(&mut self, refusals: impl IntoIterator<Item = Option<&'a Problem>>) {
        match refusals.into_iter().filter_map(Fit::of).max() {
            None => return,
            Some(Fit::Asked) => {}
            Some(Fit::Other(build)) => {
                self.assembly = Some(build);
                self.fit_other += 1;
            }
            Some(Fit::Neither) => self.fit_neither += 1,
        }
        self.compared += 1;
    }

    fn all(&self) -> usize {
        self.fit_other + self.fit_neither
    }

    /// Whether the misfits are too many for a few odd rows.
    fn are_many(&self) -> bool {
        self.all() * ENOUGH >= self.compared
    }

    /// Whether the other build explains the misfits. In a file on that build all of them fit
    /// there, apart from a few odd rows. Of bases that are wrong for another reason, one in four
    /// does.
    fn is_explained(&self) -> bool {
        self.fit_other * 10 >= self.all() * 9
    }

    /// Whether so many bases are wrong, for whatever reason, that nobody should take the answers for
    /// a result. The command then fails.
    pub fn fails(&self) -> bool {
        self.are_many() && self.all() >= FAILS
    }

    /// Whether the whole file or list seems to be on the other build.
    pub fn is_likely(&self) -> bool {
        self.is_explained() && self.are_many() && self.all() >= SURE
    }

    /// The variants that fit the other build, unless their bases are wrong for another reason.
    /// `what` is a file or a list, and `option` gives the option that asks for a build.
    pub fn other_assembly(
        &self,
        what: &str,
        option: impl FnOnce(&str) -> String,
    ) -> Option<OtherAssembly> {
        let build = self.assembly.filter(|_| self.is_explained())?;
        let (misfits, compared) = (self.fit_other, self.compared);
        let add = option(build);
        let asked = other_than(build);
        let (does, fits) = if misfits == 1 {
            ("doesn't", "fits")
        } else {
            ("don't", "fit")
        };
        let mut note =
            format!("{misfits} of {compared} variants {does} fit {asked} but {fits} {build}");
        let has_answers = self.are_many() && self.all() < compared;
        let advice = if has_answers {
            note += &format!(
                ". If this {what} is on {build}, the other answers may be about other places."
            );
            format!("Add {add}.")
        } else {
            note += if self.are_many() {
                "."
            } else {
                ", perhaps by chance."
            };
            format!("If this {what} is on {build}, add {add}.")
        };
        Some(OtherAssembly {
            assembly: build,
            misfits,
            compared,
            likely: self.is_likely(),
            note,
            add,
            advice,
        })
    }

    /// The variants whose bases are wrong, if the other build doesn't explain it. `what` is a file
    /// or a list.
    pub fn wrong_bases(&self, what: &str) -> Option<WrongBases> {
        let (misfits, compared) = (self.all(), self.compared);
        let (fit_neither, note) = match self.assembly {
            Some(_) if self.is_explained() => return None,
            // A few bad rows in a small file on the other build look like this, and so can chance.
            Some(build) if self.fit_other > self.fit_neither => {
                let (asked, fit) = (other_than(build), self.fit_other);
                let note = format!(
                    "{misfits} of {compared} variants don't fit {asked}, and {fit} of them fit {build}. Check whether this {what} is on {build}. If not, check whether the bases are from the gene's other strand, or REF and ALT are swapped."
                );
                (Some(self.fit_neither), note)
            }
            Some(build) => {
                let asked = other_than(build);
                let neither = self.fit_neither;
                let does = if neither == 1 { "doesn't" } else { "don't" };
                let note = format!(
                    "{misfits} of {compared} variants don't fit {asked}, and {neither} of them {does} fit {build} either. {CHECK}"
                );
                (Some(neither), note)
            }
            // The service may hold one build only, so nothing can be said about the other.
            None if misfits > 0 => {
                let have = if misfits == 1 { "doesn't" } else { "don't" };
                let note = format!(
                    "{misfits} of {compared} variants {have} have the reference's bases. {CHECK}"
                );
                (None, note)
            }
            None => return None,
        };
        Some(WrongBases {
            misfits,
            fit_neither,
            compared,
            note,
        })
    }
}

impl OtherAssembly {
    /// The note, and what to do.
    pub fn line(&self) -> String {
        format!("{} {}", self.note, self.advice)
    }
}
