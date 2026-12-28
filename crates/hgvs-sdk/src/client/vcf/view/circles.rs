//! Who is who in a file, and what a person picks beside its table: a part of the circles, a question
//! about the family, or a bar.

use super::super::super::files::read_ped;
use super::{Action, Question, Result, VcfAbout, VcfError, VcfView, Words};
use crate::vcf::session::{
    Ask, DiagramData, DiagramKind, DiagramResult, DiagramWho, Fault, conditions, view::Source,
};
use crate::vcf::{
    Bars, Circles, Column, FAMILY, Header, Now, Ped, People, Role, Roles, Sex, TUMOR, TWO_HITS,
    name_of, read_filter, read_without_lookups,
};
use std::path::{Path, PathBuf};

/// A diagram as it was counted last. Another question doesn't take its numbers away.
#[derive(Debug)]
pub(super) struct Drawn {
    kind: DiagramKind,
    who: Option<DiagramWho>,
    /// The filter that holds for all of it.
    within: String,
    data: DiagramData,
    is_last: bool,
}

impl Drawn {
    fn whole(&self) -> usize {
        match &self.data {
            DiagramData::Circles { whole, .. } => whole.count,
            DiagramData::Bars { total, .. } => total.count,
        }
    }
}

/// A PED file as it was read once. Whatever is said by it is from that moment, though the file may be
/// another one by now.
#[derive(Clone, PartialEq, Eq)]
pub struct PedFile {
    path: PathBuf,
    text: String,
    ped: Ped,
}

impl std::fmt::Debug for PedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Its text has names.
        let mut shown = f.debug_struct("PedFile");
        shown.field("path", &self.path).finish_non_exhaustive()
    }
}

impl PedFile {
    /// Read the file.
    pub fn read(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let text = read_ped(&path).map_err(|message| VcfError::new("usage", message))?;
        let ped = Ped::parse(&text);
        let ped = ped.map_err(|why| VcfError::new("invalid_ped", why.to_string()))?;
        Ok(Self { path, text, ped })
    }

    /// Where it was read.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Who is whose child.
    pub(super) fn ped(&self) -> &Ped {
        &self.ped
    }

    /// Whether something else stands at its place now, or nothing.
    pub fn has_changed(&self) -> bool {
        read_ped(&self.path).ok().as_ref() != Some(&self.text)
    }
}

/// What a table shows: the filter as it was typed, what was picked beside it, and the order. With it
/// a [`VcfView`] can [go back](VcfView::select) to exactly that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    typed: String,
    is_pair: bool,
    part: Option<String>,
    share: Option<String>,
    effect: Option<String>,
    sort: String,
    only_notes: bool,
}

impl Selection {
    /// The same table without its filter and what was picked.
    pub fn unfiltered(&self) -> Self {
        Self {
            is_pair: self.is_pair,
            sort: self.sort.clone(),
            ..Self::default()
        }
    }
}

impl VcfView {
    /// Say who is who, by the names of the samples and by a PED file. It counts beside what the
    /// header says, as with the options of `hgvs vcf`. False if the filter had to go, because it
    /// asks for somebody who isn't there any more.
    ///
    /// What doesn't agree fails with `role_conflict`, unless the roles overrule the others. Before
    /// the header is read, [`read_on`](Self::read_on) says so.
    pub fn say_who(&mut self, roles: Roles, ped: Option<PedFile>) -> Result<bool> {
        if self.said_who() == (&roles, ped.as_ref()) {
            return Ok(true);
        }
        let text = ped.as_ref().map(|ped| ped.text.clone());
        let mut base = self.base.clone();
        (base.roles, base.ped) = (roles, text);
        let Some(header) = self.reader.session.known_header() else {
            self.base = base;
            self.ped = ped;
            self.read_again()?;
            return Ok(true);
        };
        let people = Self::find(header, ped.as_ref(), &base.roles)?;
        let build = Ask::file_build(header, self.build.as_deref()).ok();
        let words = Words::new(header, people, build.as_deref());
        base.sample = match header.samples().len() {
            0 | 1 => None,
            _ => words.sample().map(str::to_owned),
        };
        let old = std::mem::replace(&mut self.base, base);
        let action = Action::People {
            people: words.people().roles(),
            ped: None,
        };
        let pair = Action::Pair {
            pair: is_pair_alone(words.people()),
        };
        let mut is_whole = true;
        if self.ask_all([action, pair]).is_err() {
            let question = self.question.view.current.clone();
            let sort = question.sort;
            let mut fresh = Question::default();
            fresh.current.people = words.people().roles();
            fresh.current.pair = is_pair_alone(words.people());
            is_whole = false;
            let fresh = fresh.step(Action::Sort { sort }, None);
            let asked = fresh.and_then(|question| {
                self.reader.session.ask(self.asked(&question))?;
                Ok(question)
            });
            match asked {
                Ok(question) => self.question = question,
                Err(fault) => {
                    self.base = old;
                    return Err(fault.into());
                }
            }
        }
        self.ped = ped;
        self.drawn.clear();
        self.known.clear();
        self.values = None;
        let build = self.about.take().and_then(|about| about.build);
        self.show_people(words, build);
        Ok(is_whole)
    }

    /// Who would be who with these roles and this PED file. None before the header is read.
    pub fn who(&self, roles: &Roles, ped: Option<&PedFile>) -> Result<Option<People>> {
        let header = self.reader.session.known_header();
        let people = header.map(|header| Self::find(header, ped, roles));
        people.transpose()
    }

    /// Everybody whose role is known, if there are at least two, and who says so.
    pub fn people(&self) -> Option<&People> {
        let people = self.words.as_ref()?.people();
        (!people.persons().is_empty()).then_some(people)
    }

    /// What somebody said about who is who, and the PED file.
    pub fn said_who(&self) -> (&Roles, Option<&PedFile>) {
        (&self.base.roles, self.ped.as_ref())
    }

    pub(super) fn find(header: &Header, ped: Option<&PedFile>, roles: &Roles) -> Result<People> {
        People::find(header, ped.map(PedFile::ped), roles).map_err(|why| {
            let code = if why.is_conflict() {
                "role_conflict"
            } else {
                "usage"
            };
            VcfError::new(code, why.to_string())
        })
    }

    /// Take in who is who, once the header is there.
    pub(super) fn show_people(&mut self, words: Words, build: Option<String>) {
        let header = self.reader.session.known_header();
        let samples = header.map(Header::samples).unwrap_or_default().iter();
        let people = words.people();
        let role = |name: &String| {
            let mut known = people.persons().iter();
            known.find(|person| person.sample == *name)
        };
        self.about = Some(VcfAbout {
            build,
            people: samples
                .map(|name| (name.clone(), role(name).map(|person| person.role)))
                .collect(),
        });
        self.question.view.current.people = people.roles();
        self.question.view.current.pair = is_pair_alone(people);
        let has = self.service.as_ref().and_then(|service| service.has());
        self.columns = words.columns(has);
        self.words = Some(words);
    }

    /// The circles that this file has everybody for: the child and both parents, or the tumor and
    /// its normal sample.
    pub fn rings(&self) -> Vec<&'static [Role]> {
        let Some(people) = self.people() else {
            return Vec::new();
        };
        let has = |rings: &&[Role]| rings.iter().all(|role| people.get(*role).is_some());
        [FAMILY, TUMOR].into_iter().filter(has).collect()
    }

    /// Look at the tumor and its normal sample in a file that has a family too, or at the family. What
    /// was picked for the others goes.
    pub fn show_rings(&mut self, rings: &[Role]) -> Result<()> {
        let pair = rings.contains(&Role::Tumor);
        if pair != self.question.view.current.pair {
            let mut steps = self.unpick();
            steps.push(Action::Pair { pair });
            self.ask_all(steps)?;
        }
        Ok(())
    }

    /// Who carries what, with the counts as far as they are. None if somebody is missing.
    /// [`read_on`](Self::read_on) counts.
    pub fn circles(&mut self) -> Option<Circles> {
        let all = self.rings();
        let pair = self.question.view.current.pair;
        let rings = all
            .iter()
            .find(|rings| rings.contains(&Role::Tumor) == pair);
        let rings = *rings?;
        let kind = if pair {
            DiagramKind::TumorNormal
        } else {
            DiagramKind::Family
        };
        let within = self.without(Source::Part);
        let has_pairs = has_pairs(&within);
        let child = self.people()?.get(Role::Child);
        let is_girl = child.is_some_and(|child| child.sex == Some(Sex::Female));
        let at = self.count(kind, within, None);
        let drawn = at.and_then(|at| self.drawn.get(at));
        let now = Now {
            chosen: self.part(),
            has_pairs,
            is_girl,
            is_so_far: drawn.is_none_or(|drawn| !drawn.is_last),
        };
        Some(Circles::new(rings, drawn.map(|drawn| &drawn.data), now))
    }

    /// The shares of the reads and the effects of what the child or the tumor carries. The effects
    /// need lookups: [`look_ups`](Self::look_ups) says how many.
    pub fn bars(&mut self) -> [Bars; 2] {
        // A child and a tumor can both be known though only one of them has circles.
        let who = Some(match self.question.view.current.pair {
            true => DiagramWho::Tumor,
            false => DiagramWho::Child,
        });
        let has_service = self
            .service
            .as_ref()
            .is_some_and(|service| service.has().is_some());
        [false, true].map(|is_effect| {
            let (source, kind) = match is_effect {
                true => (Source::Effect, DiagramKind::Effects),
                false => (Source::Share, DiagramKind::Shares),
            };
            let within = self.without(source);
            let has_pairs = has_pairs(&within);
            let needs_look_ups = is_effect && !has_service;
            let at = (!needs_look_ups)
                .then(|| self.count(kind, within, who))
                .flatten();
            let drawn = at.and_then(|at| self.drawn.get(at));
            let state = &self.question.view.current;
            let chosen = if is_effect {
                &state.effect
            } else {
                &state.share
            };
            let now = Now {
                chosen: chosen.as_deref(),
                has_pairs,
                is_girl: false,
                is_so_far: drawn.is_none_or(|drawn| !drawn.is_last),
            };
            Bars {
                needs_look_ups,
                ..Bars::new(is_effect, drawn.map(|drawn| &drawn.data), now)
            }
        })
    }

    /// Whether a diagram has rows to look at. [`read_on`](Self::read_on) does that.
    pub fn is_counting(&self) -> bool {
        self.reader.session.is_counting_diagrams()
    }

    /// Nobody looks at the circles any more, so nothing is counted or looked up for them. To ask for
    /// [`circles`](Self::circles) shows them again.
    pub fn hide_circles(&mut self) {
        self.hide([DiagramKind::Family, DiagramKind::TumorNormal]);
    }

    /// The same for the [`bars`](Self::bars).
    pub fn hide_bars(&mut self) {
        self.hide([DiagramKind::Shares, DiagramKind::Effects]);
    }

    fn hide(&mut self, kinds: [DiagramKind; 2]) {
        for kind in kinds {
            self.reader.session.forget_diagram(kind);
        }
        self.in_sight.retain(|one| !kinds.contains(&one.0));
    }

    /// Show only this part of the circles, or the answers to this question. If they are shown
    /// already, show everybody's again.
    pub fn pick(&mut self, id: &str) -> Result<()> {
        if id == TWO_HITS {
            let line = with_two_hits(self.typed())?;
            return self
                .set_filter(&line)
                .map_err(|error| VcfError::new("invalid_filter", error.message));
        }
        let is_chosen = self.part() == Some(&name_of(id));
        let typed = self.question.conditions.iter();
        let typed = typed.clone().position(|one| one.kind == Source::Part);
        let mut steps = Vec::new();
        match typed {
            // Its words were typed, so they go.
            Some(index) if self.question.view.current.part.is_none() => {
                steps.push(Action::Remove { index });
            }
            Some(_) if is_chosen => steps.push(Action::Home),
            _ => {}
        }
        if !is_chosen {
            steps.push(Action::Part { id: id.to_owned() });
        }
        Ok(self.ask_all(steps)?)
    }

    /// Show only this bar of the shares or of the effects, or no longer.
    pub fn pick_bar(&mut self, is_effect: bool, id: &str) -> Result<()> {
        let id = id.to_owned();
        Ok(self.ask(match is_effect {
            true => Action::Effect { id },
            false => Action::Share { id },
        })?)
    }

    /// Show everybody again, with what was typed.
    pub fn show_everybody(&mut self) -> Result<()> {
        let steps = self.unpick();
        Ok(self.ask_all(steps)?)
    }

    /// The names of what was picked. What was typed isn't among them.
    pub fn picks(&self) -> impl Iterator<Item = &str> {
        let has_part = self.question.view.current.part.is_some();
        let is_picked = move |kind| match kind {
            Source::Share | Source::Effect => true,
            Source::Part => has_part,
            Source::Own | Source::Rare => false,
        };
        let picked = self.question.conditions.iter();
        let picked = picked.filter(move |one| is_picked(one.kind));
        picked.map(|one| one.name.as_str())
    }

    /// Whether the filter asks for two hits, so that nothing can be picked beside it.
    pub fn has_two_hits(&self) -> bool {
        has_pairs(self.filter())
    }

    /// What the table shows, to [go back](Self::select) to it.
    pub fn selection(&self) -> Selection {
        let state = &self.question.view.current;
        Selection {
            typed: state.own.clone(),
            is_pair: state.pair,
            part: state.part.clone(),
            share: state.share.clone(),
            effect: state.effect.clone(),
            sort: state.sort.clone(),
            only_notes: self.only_notes(),
        }
    }

    /// Show the same as before. If not all of it fits any more, as after another start without
    /// look-ups, what doesn't is left out.
    pub fn select(&mut self, before: &Selection) {
        type Copy = fn(&Selection, &mut Selection);
        self.show_only_notes(before.only_notes);
        if self.selection() == *before || self.take(before).is_ok() {
            return;
        }
        let one_by_one: [Copy; 6] = [
            |_, _| (),
            |from, to| to.typed.clone_from(&from.typed),
            |from, to| (to.is_pair, to.part) = (from.is_pair, from.part.clone()),
            |from, to| to.share.clone_from(&from.share),
            |from, to| to.effect.clone_from(&from.effect),
            |from, to| to.sort.clone_from(&from.sort),
        ];
        let mut fits = Selection {
            is_pair: before.is_pair,
            ..Selection::default()
        };
        for copy in one_by_one {
            let mut next = fits.clone();
            copy(before, &mut next);
            if self.take(&next).is_ok() {
                fits = next;
            }
        }
    }

    fn take(&mut self, wanted: &Selection) -> Result<()> {
        let mut view = self.question.view.clone();
        let state = &mut view.current;
        if self.rings().len() > 1 {
            state.pair = wanted.is_pair;
        }
        state.own.clone_from(&wanted.typed);
        state.part.clone_from(&wanted.part);
        state.share.clone_from(&wanted.share);
        state.effect.clone_from(&wanted.effect);
        state.sort.clone_from(&wanted.sort);
        let question = view.step(Action::Show, None)?;
        if self.service.is_none() {
            let line = question.filter.as_deref().unwrap_or_default();
            read_without_lookups(line).map_err(|error| VcfError::new("usage", error.message))?;
        }
        if !wanted.sort.is_empty() && self.sorted_by(&wanted.sort).is_none() {
            return Err(VcfError::new("usage", "The table lacks this column."));
        }
        Ok(self.put(question)?)
    }

    /// The steps that take every pick back.
    pub(super) fn unpick(&self) -> Vec<Action> {
        let state = &self.question.view.current;
        let mut steps = Vec::new();
        steps.extend(state.part.as_ref().map(|_| Action::Home));
        let share = state.share.clone();
        steps.extend(share.map(|id| Action::Share { id }));
        let effect = state.effect.clone();
        steps.extend(effect.map(|id| Action::Effect { id }));
        steps
    }

    /// The name of the part that the filter asks for, picked or typed.
    fn part(&self) -> Option<&str> {
        let mut all = self.question.conditions.iter();
        let part = all.find(|one| one.kind == Source::Part);
        part.map(|one| one.name.as_str())
    }

    /// The filter without the part or the bar, because the others count beside it.
    fn without(&self, source: Source) -> String {
        let mut all = self.question.conditions.iter();
        let own = all.position(|one| one.kind == source);
        let other = own.and_then(|index| {
            let view = self.question.view.clone();
            view.step(Action::Remove { index }, None).ok()?.filter
        });
        other.unwrap_or_else(|| self.filter().to_owned())
    }

    /// Have a diagram counted. Its place among those that were.
    fn count(
        &mut self,
        kind: DiagramKind,
        within: String,
        who: Option<DiagramWho>,
    ) -> Option<usize> {
        let mut all = self.drawn.iter();
        let at = all.position(|one| one.kind == kind);
        let known = at.and_then(|at| self.drawn.get(at));
        let known = known.filter(|one| one.within == within && one.who == who);
        if known.is_some_and(|known| known.is_last) {
            return at;
        }
        self.see((kind, within.clone(), who));
        let session = &mut self.reader.session;
        let known = at.and_then(|at| self.drawn.get(at));
        let known = known.filter(|one| one.within == within && one.who == who);
        let (data, is_last) = match session.diagram(kind, Some(within.clone()), who) {
            Ok(Some(DiagramResult::Final(data))) => (data, true),
            Ok(Some(DiagramResult::Waiting { so_far, .. })) => (so_far, false),
            Ok(None) => (session.diagram_so_far(kind)?.clone(), false),
            // The file can't be read any further, and what was counted before stays.
            Err(_) => return known.and(at),
        };
        let drawn = Drawn {
            kind,
            who,
            within,
            data,
            is_last,
        };
        // After another question the counting starts again. Until it has come as far, the numbers stay.
        if !is_last && known.is_some_and(|known| known.whole() > drawn.whole()) {
            return at;
        }
        if let Some(slot) = at.and_then(|at| self.drawn.get_mut(at)) {
            *slot = drawn;
            return at;
        }
        self.drawn.push(drawn);
        Some(self.drawn.len() - 1)
    }
}

/// Which diagram it is, the filter that holds for all of it, and whose it is.
pub(super) type Sight = (DiagramKind, String, Option<DiagramWho>);

impl VcfView {
    /// A diagram comes into sight. A yes to other look-ups is no yes to those that only it needs.
    fn see(&mut self, one: Sight) {
        if self.in_sight.contains(&one) {
            return;
        }
        let looks_up = one.0 == DiagramKind::Effects || Self::needs_look_ups(&one.1);
        // The table asks for the same variants and more.
        let is_part = one.1 == self.filter() && self.reader.session.rows_to_look_up() > 0;
        if looks_up && !is_part {
            self.ask_for(&one);
        }
        self.in_sight.retain(|other| other.0 != one.0);
        self.in_sight.push(one);
    }
}

/// Whether the tumor and its normal sample have circles, and no family has.
fn is_pair_alone(people: &People) -> bool {
    let has = |rings: &[Role]| rings.iter().all(|role| people.get(*role).is_some());
    has(TUMOR) && !has(FAMILY)
}

fn has_pairs(line: &str) -> bool {
    read_filter(line).is_ok_and(|filter| filter.names(&Column::two_hits))
}

/// The line with the condition for two hits, or without it if it is there.
fn with_two_hits(line: &str) -> std::result::Result<String, Fault> {
    let steps = conditions(line)?;
    let is_it = |step: &crate::filter::Step| {
        let simple = step.simple.as_ref();
        simple.is_some_and(|simple| simple.field == TWO_HITS)
    };
    if steps.iter().any(is_it) {
        let others = steps.iter().filter(|step| !is_it(step));
        let others: Vec<_> = others.map(|step| step.text.as_str()).collect();
        return Ok(others.join(" and "));
    }
    Ok(match steps.is_empty() {
        true => TWO_HITS.to_owned(),
        false if read_filter(line).is_ok_and(|filter| filter.is_choice()) => {
            format!("({line}) and {TWO_HITS}")
        }
        false => format!("{line} and {TWO_HITS}"),
    })
}
