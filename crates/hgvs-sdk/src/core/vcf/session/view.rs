//! A viewer's question and its return points. Only the typed line is input to the editor.
//! The reader's line is output, never the source of a selection or a history entry.

use super::super::super::filter::{Comparison, Kind, Simple, Step};
use super::super::{Role, Roles, Sex, present, reply::INHERITED_TERMS};
use super::ask::{Capabilities, Fault, conditions, read_filter, read_sort, write};
use super::diagram::{self, ANY_GT};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Fault>;

fn invalid(message: &str) -> Fault {
    Fault::new("usage", message)
}

/// A snapshot includes every choice, even a draft that the reader cannot yet use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct State {
    pub own: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    pub added: Vec<Simple>,
    pub groups: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub page: usize,
    pub keep_unknown: bool,
    pub only_notes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    pub rare: bool,
    pub people: Roles,
    pub pair: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    pub sort: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<Capabilities>,
    pub combinations: bool,
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_row: Option<String>,
    pub left_out_by_share: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    pub reason: String,
}

/// The current state occupies the gap at cursor. The states before and after
/// that gap are stored in order, without a second copy of the current one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    #[serde(flatten)]
    pub current: State,
    trail: Vec<State>,
    cursor: usize,
}

/// One gesture. Indices refer to visible conditions, never to clauses inside a bar.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Show,
    Type { text: String },
    Add { condition: Simple },
    Replace { index: usize, condition: Simple },
    Remove { index: usize },
    Group { name: String },
    Part { id: String },
    Home,
    Share { id: String },
    Effect { id: String },
    Rare,
    Clear,
    Sample { sample: String },
    People { people: Roles, ped: Option<String> },
    Pair { pair: bool },
    Sort { sort: String },
    Build { build: Capabilities },
    Keep,
    Notes,
    Row { row: String },
    Page { page: usize },
    Unsaid { text: String },
    LeftOut,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Own,
    Part,
    Share,
    Effect,
    Rare,
}

/// A visible condition and the last step of the reader that it includes.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chip {
    pub kind: Source,
    pub name: String,
    pub at: usize,
    pub editable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves: Option<usize>,
    #[serde(skip)]
    partial: bool,
    #[serde(skip)]
    own: Vec<usize>,
}

impl Chip {
    fn new(kind: Source, name: String, at: usize) -> Self {
        Self {
            kind,
            name,
            at,
            editable: false,
            leaves: None,
            partial: false,
            own: vec![],
        }
    }
}

/// Counts for this same question, supplied after the reader has started answering it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    file_id: String,
    filter: String,
    sort: String,
    keep_unknown: bool,
    sample: Option<String>,
    people: Vec<CountedPerson>,
    build: Option<Capabilities>,
    #[serde(default)]
    left_out_by_share: bool,
    transcripts: Option<super::ask::Scope>,
    listed: usize,
    decided: bool,
    conditions: Vec<Count>,
}
#[derive(Debug, Deserialize)]
struct CountedPerson {
    role: Role,
    sample: String,
    sex: Option<Sex>,
}

impl Counts {
    fn matches(&self, v: &State) -> bool {
        self.decided
            && v.file_id.as_ref() == Some(&self.file_id)
            && self
                .transcripts
                .as_ref()
                .is_none_or(|s| matches!(s, super::ask::Scope::Word(w) if w == "canonical"))
            && !v.only_notes
            && !v.left_out_by_share
            && self.sort == v.sort
            && self.keep_unknown == v.keep_unknown
            && self.sample == v.sample
            && self.build == v.build
            && self.left_out_by_share == v.left_out_by_share
            && Role::ALL.into_iter().all(|role| {
                let known = self.people.iter().find(|person| person.role == role);
                known.map(|p| p.sample.as_str()) == v.people.get(role)
                    && (role != Role::Child || known.and_then(|p| p.sex) == v.people.sex)
            })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Count {
    text: String,
    variants: usize,
    #[serde(default)]
    at_most: bool,
}

/// An unavailable question stays intact but gives neither a command nor a filter to run.
#[derive(Debug, Serialize)]
pub struct Change {
    pub view: View,
    pub history: &'static str,
    pub pop: usize,
    pub conditions: Vec<Chip>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(rename = "noCommand", skip_serializing_if = "Option::is_none")]
    pub no_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn toggle(slot: &mut Option<String>, id: String) {
    *slot = (slot.as_ref() != Some(&id)).then_some(id);
}

impl View {
    /// Take one step. Navigation swaps whole snapshots across the cursor.
    pub fn step(mut self, action: Action, counts: Option<Counts>) -> Result<Change> {
        if self.cursor > self.trail.len() {
            return Err(invalid("There is no such history entry."));
        }
        if let Err(fault) = conditions(&self.current.own) {
            self.current.draft = Some(Draft {
                text: std::mem::take(&mut self.current.own),
                reason: fault.message,
            });
        }
        let mut history = "replace";
        match action {
            Action::Back | Action::Forward => {
                let back = matches!(action, Action::Back);
                let at = if back {
                    self.cursor.checked_sub(1)
                } else {
                    Some(self.cursor)
                };
                if let Some(other) = at.and_then(|i| self.trail.get_mut(i)) {
                    std::mem::swap(&mut self.current, other);
                    if back {
                        self.cursor -= 1;
                        history = "pop";
                    } else {
                        self.cursor += 1;
                        history = "forward";
                    }
                }
            }
            Action::Show => (),
            _ => {
                let previous = self.current.clone();
                let visit = matches!(action, Action::Unsaid { .. } | Action::LeftOut);
                let selection = matches!(
                    action,
                    Action::Home
                        | Action::Part { .. }
                        | Action::Share { .. }
                        | Action::Effect { .. }
                        | Action::Remove { .. }
                );
                self.current.change(action)?;
                let now = &self.current;
                let changed = selection
                    && (previous.part != now.part
                        || previous.share != now.share
                        || previous.effect != now.effect);
                let removed = changed
                    && (previous.part.is_some() && now.part.is_none()
                        || previous.share.is_some() && now.share.is_none()
                        || previous.effect.is_some() && now.effect.is_none());
                if removed
                    && self.cursor.checked_sub(1).and_then(|i| self.trail.get(i)) == Some(now)
                {
                    self.cursor -= 1;
                    // The state in this slot already equals the new current state.
                    if let Some(slot) = self.trail.get_mut(self.cursor) {
                        *slot = previous;
                    }
                    history = "pop";
                } else if visit || changed || previous.open_row.is_none() && now.open_row.is_some()
                {
                    self.trail.truncate(self.cursor);
                    self.trail.push(previous);
                    self.cursor += 1;
                    history = "push";
                }
            }
        }
        self.answer(history, counts)
    }

    fn answer(self, history: &'static str, counts: Option<Counts>) -> Result<Change> {
        let state = &self.current;
        let (line, mut chips) = state.compose()?;
        let filter = (!line.trim().is_empty())
            .then(|| read_filter(&line))
            .transpose()?;
        let order = (!state.sort.trim().is_empty())
            .then(|| read_sort(&state.sort))
            .transpose()?;
        let error = state
            .build
            .as_ref()
            .and_then(|b| b.check(filter.as_ref(), order.as_ref()).err())
            .map(|f| f.message);
        if error.is_none()
            && let (Some(counts), Some(filter)) = (counts, filter)
            && counts.filter == line
            && counts.matches(state)
            && counts
                .conditions
                .iter()
                .map(|c| &c.text)
                .eq(filter.steps().iter().map(|s| &s.text))
        {
            // A later lookup can restrict even the first counter to alternate
            // alleles carried by the sample. That is not a count of the prefix.
            let before = filter.steps_before(&|c| c.reply_field().is_some());
            let lookup = before < counts.conditions.len();
            for chip in chips.iter_mut().filter(|c| !c.partial) {
                // The step counters count matches. Only the final list also
                // counts unjudged rows when the person asks to see them.
                if chip.at + 1 == counts.conditions.len() {
                    chip.leaves = Some(counts.listed);
                } else if !counts.keep_unknown
                    && (!lookup || chip.at >= before)
                    && let Some(count) = counts.conditions.get(chip.at)
                    && !count.at_most
                {
                    chip.leaves = Some(count.variants);
                }
            }
        }
        let (command, no_command) = match error.clone().map_or_else(|| state.command(&line), Err) {
            Ok(line) => (Some(line), None),
            Err(reason) => (None, Some(reason)),
        };
        Ok(Change {
            view: self,
            history,
            pop: usize::from(history == "pop"),
            no_command,
            conditions: chips,
            filter: error.is_none().then_some(line),
            command,
            error,
        })
    }
}

impl State {
    fn focal(&self) -> Option<Role> {
        diagram::focus(|role| self.people.get(role).is_some(), self.pair)
    }

    fn people(&mut self, people: Roles, pair: bool) {
        let previous = self.focal();
        self.people = people;
        self.pair = pair;
        let next = self.focal();
        if let Some(sample) = next.and_then(|role| self.people.get(role)) {
            self.sample = Some(sample.to_owned());
        }
        if next != previous {
            self.share = None;
            self.effect = None;
            self.part = None;
        }
        if self.people.sex == Some(Sex::Female)
            && self
                .part
                .as_deref()
                .is_some_and(|id| id.split('-').next() == Some("x_from_mother"))
        {
            self.part = None;
        }
    }

    fn change(&mut self, action: Action) -> Result<()> {
        if let Action::Type { text } = &action
            && let Err(fault) = conditions(text)
        {
            self.draft = Some(Draft {
                text: text.clone(),
                reason: fault.message,
            });
            return Ok(());
        }
        self.prepare(&action);
        self.apply(action)
    }

    fn prepare(&mut self, action: &Action) {
        if !matches!(action, Action::Row { .. }) {
            self.page = 0;
        }
        if matches!(
            action,
            Action::Type { .. }
                | Action::Add { .. }
                | Action::Remove { .. }
                | Action::Replace { .. }
                | Action::Group { .. }
                | Action::Rare
                | Action::Clear
                | Action::Share { .. }
                | Action::Effect { .. }
                | Action::Part { .. }
                | Action::Home
                | Action::Unsaid { .. }
                | Action::LeftOut
        ) {
            self.keep_unknown = false;
            self.left_out_by_share = false;
        }
        if matches!(action, Action::Unsaid { .. } | Action::LeftOut) {
            self.only_notes = false;
            self.open_row = None;
        }
        if matches!(action, Action::Clear | Action::Unsaid { .. }) {
            self.own.clear();
            self.draft = None;
            self.added.clear();
            self.groups.clear();
            self.part = None;
            self.share = None;
            self.effect = None;
            self.rare = false;
        }
    }

    fn apply(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Type { text } | Action::Unsaid { text } => {
                self.draft = None;
                self.own = text;
            }
            Action::Add { condition } => self.added.push(condition),
            Action::Replace { index, condition } => self.replace(index, condition)?,
            Action::Remove { index } => self.remove(index)?,
            Action::Group { name } => {
                if let Some(i) = self.groups.iter().position(|s| *s == name) {
                    self.groups.remove(i);
                } else {
                    self.groups.push(name);
                }
            }
            Action::Share { id } => toggle(&mut self.share, id),
            Action::Effect { id } => toggle(&mut self.effect, id),
            Action::Rare => self.rare = !self.rare,
            Action::Part { id } => toggle(&mut self.part, id),
            Action::Home => self.part = None,
            Action::People { people, ped } => {
                self.ped = ped;
                self.people(people, self.pair);
            }
            Action::Pair { pair } => self.people(self.people.clone(), pair),
            Action::Sample { sample } => self.sample = Some(sample),
            Action::Build { build } => self.build = Some(build),
            Action::Sort { sort } => self.sort = sort,
            Action::Page { page } => self.page = page,
            Action::Notes => self.only_notes = !self.only_notes,
            Action::Keep => self.keep_unknown = !self.keep_unknown,
            Action::Row { row } => self.open_row = Some(row),
            Action::LeftOut => self.left_out_by_share = true,
            Action::Clear | Action::Show | Action::Back | Action::Forward => (),
        }
        Ok(())
    }

    fn command(&self, line: &str) -> std::result::Result<String, String> {
        if self.file.is_empty() {
            return Err("Choose a file for the command.".into());
        }
        if self.people.overrule {
            return Err(
                "The command cannot override people named in the pedigree or file header.".into(),
            );
        }
        if self.only_notes {
            return Err("The command cannot show only rows with notes.".into());
        }
        if line.trim().is_empty() {
            if self.keep_unknown || self.left_out_by_share {
                return Err("The command needs a filter to include or exclude these rows.".into());
            }
            if self.sort.trim().is_empty()
                && (self.sample.is_some() || self.ped.is_some() || self.people != Roles::default())
            {
                return Err(
                    "The command needs a filter or sort to select samples or people.".into(),
                );
            }
        }
        if self
            .sample
            .as_deref()
            .into_iter()
            .chain(
                Role::ALL
                    .into_iter()
                    .filter_map(|role| self.people.get(role)),
            )
            .any(|s| s.starts_with('-'))
        {
            return Err(
                "The command cannot select a sample whose name starts with a hyphen.".into(),
            );
        }
        Ok(self.shell(line))
    }

    fn shell(&self, line: &str) -> String {
        let quote = |s: &str| {
            if !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b))
            {
                s.to_owned()
            } else {
                format!("'{}'", s.replace('\'', "'\\''"))
            }
        };
        let path = |s: &str| {
            if s.starts_with('-') {
                quote(&format!("./{s}"))
            } else {
                quote(s)
            }
        };
        let mut args = vec!["hgvs vcf".to_owned()];
        if let Some(sample) = &self.sample {
            args.push(format!("--sample {}", quote(sample)));
        }
        if let Some(ped) = &self.ped {
            args.push(format!("--ped {}", path(ped)));
        }
        for role in Role::ALL {
            if let Some(sample) = self.people.get(role) {
                args.push(format!("--{} {}", role.name(), quote(sample)));
            }
        }
        if let Some(sex) = self.people.sex {
            args.push(format!("--sex {}", sex.name()));
        }
        if let Some(build) = &self.build {
            let flag = if build.over_header {
                "--force-assembly"
            } else {
                "--assembly"
            };
            args.push(format!("{flag} {}", build.assembly));
        }
        if !line.trim().is_empty() {
            args.push(format!("--filter {}", quote(line)));
        }
        if !self.sort.trim().is_empty() {
            args.push(format!("--sort {}", quote(&self.sort)));
        }
        if self.left_out_by_share {
            args.push("--left-out-by-share".into());
        }
        if self.keep_unknown {
            args.push("--keep-unknown".into());
        }
        args.push(path(&self.file));
        args.join(" ")
    }

    fn chip(&self, index: usize) -> Result<Chip> {
        self.compose()?
            .1
            .into_iter()
            .nth(index)
            .ok_or_else(|| invalid("There is no such condition."))
    }

    fn remove(&mut self, index: usize) -> Result<()> {
        let chip = self.chip(index)?;
        if !chip.own.is_empty() {
            return self.patch(&chip.own, None);
        }
        match chip.kind {
            Source::Part => self.part = None,
            Source::Rare => self.rare = false,
            Source::Share => self.share = None,
            Source::Effect => self.effect = None,
            Source::Own => return Err(invalid("There is no such condition.")),
        }
        Ok(())
    }

    fn replace(&mut self, index: usize, condition: Simple) -> Result<()> {
        let chip = self.chip(index)?;
        if chip.kind != Source::Own {
            return Err(invalid("Choose another part or bar instead."));
        }
        self.patch(&chip.own, Some(condition))
    }

    // The editor numbers typed steps first, then additions, then any standalone group.
    fn patch(&mut self, indices: &[usize], new: Option<Simple>) -> Result<()> {
        let own = conditions(&self.own)?;
        let mut changed = false;
        for &i in indices.iter().rev() {
            if let Some(at) = i.checked_sub(own.len()) {
                if at == self.added.len() {
                    self.groups.clear();
                    self.added.extend(new.clone());
                } else if let Some(slot) = self.added.get_mut(at) {
                    if slot.field == "clinvar" {
                        self.groups.clear();
                    }
                    if let Some(value) = &new {
                        slot.clone_from(value);
                    } else {
                        self.added.remove(at);
                    }
                }
            } else {
                changed = true;
                if own
                    .get(i)
                    .and_then(|s| s.simple.as_ref())
                    .is_some_and(|s| s.field == "clinvar")
                {
                    self.groups.clear();
                }
            }
        }
        if !changed {
            return Ok(());
        }
        let new = new.as_ref().map(write).transpose()?;
        // Positions count characters. Splice only at parsed boundaries, including for
        // quoted text containing "and" and non-ASCII sample values.
        let starts: Vec<_> = self.own.char_indices().map(|(at, _)| at).collect();
        let start = |s: &Step| {
            starts
                .get(s.position.saturating_sub(1))
                .copied()
                .unwrap_or_default()
        };
        let end = |s: &Step| start(s) + s.text.len();
        let mut previous = own.first().map_or(0, start);
        let mut text = self.own.get(..previous).unwrap_or_default().to_owned();
        let mut kept = false;
        for (i, step) in own.iter().enumerate() {
            let value = if !indices.contains(&i) {
                Some(step.text.as_str())
            } else if indices.first() == Some(&i) {
                new.as_deref()
            } else {
                None
            };
            if let Some(value) = value {
                if kept {
                    text.push_str(self.own.get(previous..start(step)).unwrap_or_default());
                }
                text.push_str(value);
                kept = true;
            }
            previous = end(step);
        }
        text.push_str(self.own.get(previous..).unwrap_or_default());
        self.own = text;
        Ok(())
    }

    // Apply group gestures to a copy. Toggling a group back always restores
    // the exact spelling, operator and terms the person supplied.
    fn edited(&self) -> Result<Vec<Step>> {
        let mut list = conditions(&self.own)?;
        for added in &self.added {
            list.extend(conditions(&write(added)?)?);
        }
        if !self.groups.is_empty() {
            self.group(&mut list)?;
        }
        Ok(list)
    }

    fn group(&self, list: &mut Vec<Step>) -> Result<()> {
        let mut chosen = Simple {
            field: "clinvar".into(),
            test: Comparison::Has,
            not: false,
            values: vec![],
            or_missing: false,
        };
        let mut at = list.len();
        let mut has = false;
        for (i, step) in list.iter().enumerate() {
            let Some(old) = step.simple.as_ref().filter(|s| s.field == "clinvar") else {
                continue;
            };
            if !present::editable(old, list) {
                return Err(invalid("Edit the ClinVar condition in the filter."));
            }
            at = i;
            has = old.test == Comparison::Has;
            chosen.or_missing = old.or_missing || old.test == Comparison::Missing;
            for value in &old.values {
                // A word for a variant without a classification stays beside the terms.
                let terms = if let Some(term) = INHERITED_TERMS
                    .iter()
                    .chain(present::WITHOUT)
                    .find(|t| t.eq_ignore_ascii_case(value))
                {
                    vec![*term]
                } else {
                    Kind::Terms(INHERITED_TERMS).terms_in(value)
                };
                if terms.is_empty() {
                    return Err(invalid("This classification has no known terms."));
                }
                for term in terms {
                    if !chosen.values.iter().any(|v| v == term) {
                        chosen.values.push(term.into());
                    }
                }
            }
        }
        for name in &self.groups {
            let (_, group) = present::ALL
                .into_iter()
                .find(|(k, _)| *k == name)
                .ok_or_else(|| invalid("Unknown ClinVar group."))?;
            let remove = has
                && group
                    .iter()
                    .all(|term| chosen.values.iter().any(|v| v == term));
            chosen.values.retain(|v| !group.contains(&v.as_str()));
            if !remove {
                chosen.values.extend(group.map(String::from));
            }
        }
        if chosen.values.is_empty() {
            if !chosen.or_missing {
                // Keep the slot for edits of later clauses.
                if let Some(step) = list.get_mut(at) {
                    step.text.clear();
                    step.simple = None;
                }
                return Ok(());
            }
            chosen.test = Comparison::Missing;
            chosen.or_missing = false;
        }
        let step = Step {
            text: write(&chosen)?,
            simple: Some(chosen),
            position: 1,
        };
        if let Some(slot) = list.get_mut(at) {
            *slot = step;
        } else {
            list.push(step);
        }
        Ok(())
    }

    fn prefix(&self, bar: bool) -> String {
        let default = if bar || self.people.child.is_some() && self.people.tumor.is_some() {
            diagram::prefix(self.focal())
        } else {
            String::new()
        };
        diagram::reading_prefix(&self.people, self.sample.as_deref(), default)
    }

    pub(crate) fn typed_filter(&self) -> Result<String> {
        diagram::qualify(&self.own, &self.prefix(false))
    }

    fn compose(&self) -> Result<(String, Vec<Chip>)> {
        let own = self.edited()?;
        let focal = self.focal();
        let bars = self.share.is_some() || self.effect.is_some();
        let selected = self.part.is_some() || bars;
        let mut line = Line {
            prefix: self.prefix(bars),
            ..Line::default()
        };
        let parts = focal
            .map(|role| diagram::parts(role == Role::Child))
            .unwrap_or_default();
        if (selected || self.rare && own.is_empty()) && focal.is_some() {
            line.include(ANY_GT)?;
        }
        if let Some(id) = &self.part {
            let (_, text) = parts
                .iter()
                .find(|(k, _)| k == id)
                .ok_or_else(|| invalid("This part needs other people."))?;
            if self.people.sex == Some(Sex::Female) && id.split('-').next() == Some("x_from_mother")
            {
                return Err(invalid("This question is about a boy."));
            }
            line.add(Source::Part, present::part_name(id), text)?;
        }
        if bars {
            let subject = diagram::prefix(focal);
            line.include(&diagram::carried(&subject))?;
            for (kind, bar) in [(Source::Share, &self.share), (Source::Effect, &self.effect)] {
                let Some(id) = bar else { continue };
                let effect = kind == Source::Effect;
                let text = diagram::bar(&subject, effect, id)
                    .ok_or_else(|| invalid("Unknown chart bar."))?;
                line.add(kind, present::bar_name(effect, id), &text)?;
            }
        }
        if self.rare {
            line.add(Source::Rare, Some("Rare".into()), "rare")?;
        }
        let typed = if self.part.is_none() {
            typed_part(&own, &parts)?
        } else {
            None
        };
        let choice = !self.own.trim().is_empty() && read_filter(&self.own)?.is_choice();
        let text = line.typed(&own, typed, choice, self)?;
        Ok((text, line.chips))
    }
}

// Identity comes from a parsed clause. Only a clause supplied by a control can
// absorb a matching typed occurrence. Two typed occurrences always stay two.
fn same(a: &Step, b: &Step) -> bool {
    match (&a.simple, &b.simple) {
        (Some(x), Some(y)) if x.test == Comparison::In && y.test == Comparison::In => {
            let (mut x, mut y) = (x.clone(), y.clone());
            x.values.sort();
            y.values.sort();
            x == y
        }
        (Some(x), Some(y)) => x == y,
        _ => a.text == b.text,
    }
}

fn typed_part(own: &[Step], parts: &[(String, String)]) -> Result<Option<Chip>> {
    if !own.iter().any(|s| {
        s.simple.as_ref().is_some_and(|v| {
            v.field.contains('.')
                || v.field == "well_read"
                || present::ASKS.iter().any(|(id, _, _)| *id == v.field)
        }) || s.simple.is_none()
    }) {
        return Ok(None);
    }
    for (id, text) in parts {
        let indices: Option<Vec<_>> = conditions(text)?
            .iter()
            .map(|part| own.iter().rposition(|s| same(s, part)))
            .collect();
        if let Some(mut indices) = indices
            && let Some(name) = present::part_name(id)
        {
            indices.sort_unstable();
            let mut chip = Chip::new(Source::Part, name, 0);
            chip.own = indices;
            return Ok(Some(chip));
        }
    }
    Ok(None)
}

#[derive(Default)]
struct Line {
    prefix: String,
    steps: Vec<Step>,
    chips: Vec<Chip>,
}

impl Line {
    fn include(&mut self, text: &str) -> Result<()> {
        for step in conditions(text)? {
            if !self.steps.iter().any(|s| same(s, &step)) {
                self.steps.push(step);
            }
        }
        Ok(())
    }

    fn add(&mut self, kind: Source, name: Option<String>, text: &str) -> Result<()> {
        self.include(text)?;
        self.chips.push(Chip::new(
            kind,
            name.ok_or_else(|| invalid("No such choice."))?,
            self.steps.len().saturating_sub(1),
        ));
        Ok(())
    }

    fn typed(
        &mut self,
        own: &[Step],
        mut part: Option<Chip>,
        choice: bool,
        view: &State,
    ) -> Result<String> {
        let generated = self.steps.len();
        let verbatim = generated == 0 && view.groups.is_empty();
        let any = conditions(ANY_GT)?;
        let mut available: Vec<_> = (0..generated).collect();
        for (i, step) in own.iter().enumerate() {
            if step.text.is_empty() {
                continue;
            }
            let found = available
                .iter()
                .position(|&at| self.steps.get(at).is_some_and(|s| same(step, s)));
            if let Some(n) = found {
                available.remove(n);
            } else {
                let mut next = step.clone();
                if !verbatim {
                    next.text = diagram::qualify(&step.text, &self.prefix)?;
                }
                if choice && i == 0 && (generated > 0 || own.len() > 1) {
                    next.text = format!("({})", next.text);
                }
                self.steps.push(next);
            }
            // A typed duplicate of a generated step has already been counted.
            // Its displayed count must still include everything up to this point.
            let at = self.steps.len() - 1;
            if view.focal().is_some() && any.iter().any(|s| same(step, s)) {
                continue;
            }
            if let Some(group) = &mut part
                && group.own.contains(&i)
            {
                group.at = at;
                if group.own.last() == Some(&i)
                    && let Some(chip) = part.take()
                {
                    self.chips.push(chip);
                }
                continue;
            }
            let mut chip = Chip::new(Source::Own, present::describe(step, view.combinations), at);
            chip.editable = step
                .simple
                .as_ref()
                .is_some_and(|s| present::editable(s, own));
            chip.partial = part
                .as_ref()
                .is_some_and(|p| p.own.first().is_some_and(|first| *first < i));
            chip.own.push(i);
            self.chips.push(chip);
        }
        if verbatim {
            if view.added.is_empty() {
                return view.typed_filter();
            }
            let mut pieces = vec![];
            if !view.own.trim().is_empty() {
                pieces.push(if choice {
                    format!("({})", view.own)
                } else {
                    view.own.clone()
                });
            }
            for added in &view.added {
                pieces.push(write(added)?);
            }
            return diagram::qualify(&pieces.join(" and "), &self.prefix);
        }
        Ok(self
            .steps
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" and "))
    }
}
