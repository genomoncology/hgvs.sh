//! Who is who in a file: a child with its parents, or a tumor with its normal sample. What the header
//! or a PED file says stands there already. Nothing is guessed from a name.

use super::app::{Cursor, File, Move};
use super::draw::{BOLD, DOUBT, FAULT, PLAIN, Page, QUIET, clean, cut, width, wrap};
use hgvs_sh::{
    PedFile, VcfView, shown_path,
    vcf::{People, Role, RoleSource, Roles, Sex},
};
use ratatui::crossterm::event::KeyCode;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Ped,
    Of(Role),
    Sex,
}

/// The answers while somebody gives them.
#[derive(Debug)]
pub(super) struct Who {
    /// What somebody says here. The header and the PED file fill the rest.
    roles: Roles,
    /// The PED files that fit, as they were read when this opened, and the place of the one that counts.
    peds: Vec<PedFile>,
    ped: Option<usize>,
    /// Who is who with all of it.
    found: People,
    fault: Option<String>,
    samples: Vec<String>,
    lines: Vec<Line>,
    cursor: Cursor,
    /// Letters of a sample's name.
    typed: String,
}

/// What a key led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    GoesOn,
    Done,
    Dropped,
}

fn role_of(roles: &mut Roles, role: Role) -> &mut Option<String> {
    match role {
        Role::Child => &mut roles.child,
        Role::Father => &mut roles.father,
        Role::Mother => &mut roles.mother,
        Role::Tumor => &mut roles.tumor,
        Role::Normal => &mut roles.normal,
    }
}

impl Who {
    pub(super) fn new(view: &VcfView) -> Self {
        let (roles, said) = view.said_who();
        let mut peds = view.peds();
        let mut ped = None;
        if let Some(said) = said {
            let known = peds.iter().position(|one| one.path() == said.path());
            ped = known.or_else(|| {
                // Another folder's, or it is gone or useless now.
                peds.insert(
                    0,
                    PedFile::read(said.path()).unwrap_or_else(|_| said.clone()),
                );
                Some(0)
            });
        }
        let is_open = view
            .people()
            .is_none_or(|one| one.get(Role::Child).is_none());
        if is_open && !peds.is_empty() {
            ped = ped.or(Some(0));
        }
        let mut lines = vec![Line::Of(Role::Child), Line::Of(Role::Father)];
        lines.extend([Line::Of(Role::Mother), Line::Sex]);
        lines.extend([Line::Of(Role::Tumor), Line::Of(Role::Normal)]);
        if !peds.is_empty() {
            lines.insert(0, Line::Ped);
        }
        let about = view.about().map(|about| about.people.iter());
        let samples = about.into_iter().flatten().map(|(name, _)| name.clone());
        let mut who = Self {
            roles: roles.clone(),
            peds,
            ped,
            found: People::default(),
            fault: None,
            samples: samples.collect(),
            lines,
            cursor: Cursor::default(),
            typed: String::new(),
        };
        who.find(view);
        who
    }

    fn ped(&self) -> Option<&PedFile> {
        self.ped.and_then(|at| self.peds.get(at))
    }

    /// Put together what everybody says. What a person says here counts more than the others.
    fn find(&mut self, view: &VcfView) {
        self.roles.overrule = false;
        let mut found = view.who(&self.roles, self.ped());
        if matches!(&found, Err(error) if error.code() == "role_conflict") {
            self.roles.overrule = true;
            found = view.who(&self.roles, self.ped());
        }
        self.fault = None;
        match found {
            Ok(people) => self.found = people.unwrap_or_default(),
            Err(error) => self.fault = Some(error.to_string()),
        }
    }

    pub(super) fn press(
        &mut self,
        code: KeyCode,
        view: &mut VcfView,
        notice: &mut Option<String>,
    ) -> Told {
        if let Some(way) = Move::of(code, true) {
            self.cursor.go(way, self.lines.len());
            self.cursor.fit(self.lines.len(), self.lines.len());
            self.typed.clear();
            return Told::GoesOn;
        }
        match code {
            KeyCode::Esc => return Told::Dropped,
            KeyCode::Enter if self.fault.is_none() => {
                return match view.say_who(self.roles.clone(), self.ped().cloned()) {
                    Ok(is_whole) => {
                        let text = "The filter asked for somebody else, so it is off.";
                        let text = (!is_whole).then(|| text.to_owned());
                        *notice = changed(view).or(text);
                        Told::Done
                    }
                    Err(error) => {
                        self.fault = Some(error.to_string());
                        Told::GoesOn
                    }
                };
            }
            KeyCode::Right => self.turn(true),
            KeyCode::Left => self.turn(false),
            KeyCode::Char(sign) => {
                self.typed.push(sign);
                self.seek();
            }
            KeyCode::Backspace => {
                self.typed.pop();
                self.seek();
            }
            _ => return Told::GoesOn,
        }
        self.find(view);
        Told::GoesOn
    }

    fn line(&self) -> Option<Line> {
        self.lines.get(self.cursor.mark).copied()
    }

    /// Take the next answer. Before the first one stands that nobody says it here.
    fn turn(&mut self, to_right: bool) {
        self.typed.clear();
        let next = |at: Option<usize>, count: usize| {
            let at = at.map_or(0, |at| at + 1);
            let next = if to_right { at + 1 } else { at + count };
            (next % (count + 1)).checked_sub(1)
        };
        match self.line() {
            Some(Line::Ped) => self.ped = next(self.ped, self.peds.len()),
            Some(Line::Sex) => {
                const SEXES: [Sex; 2] = [Sex::Female, Sex::Male];
                let now = self.roles.sex.or(self.found.roles().sex);
                let now = SEXES.iter().position(|sex| Some(*sex) == now);
                self.roles.sex = next(now, 2).and_then(|at| SEXES.get(at)).copied();
            }
            Some(Line::Of(role)) => {
                let shown = self.shown(role).map(|(name, _)| name);
                let now = self
                    .samples
                    .iter()
                    .position(|name| Some(name) == shown.as_ref());
                let now = next(now, self.samples.len());
                let name = now.and_then(|at| self.samples.get(at)).cloned();
                *role_of(&mut self.roles, role) = name;
            }
            None => {}
        }
    }

    /// The first sample with the typed letters.
    fn seek(&mut self) {
        let Some(Line::Of(role)) = self.line() else {
            return self.typed.clear();
        };
        let typed = self.typed.to_lowercase();
        let mut all = self.samples.iter();
        let found = all.find(|name| !typed.is_empty() && name.to_lowercase().contains(&typed));
        if let Some(name) = found {
            *role_of(&mut self.roles, role) = Some(name.clone());
        }
    }

    /// The sample of a role, and who says so.
    fn shown(&self, role: Role) -> Option<(String, RoleSource)> {
        let mut roles = self.roles.clone();
        if let Some(name) = role_of(&mut roles, role).take() {
            return Some((name, RoleSource::Asked));
        }
        let person = self.found.get(role)?;
        Some((person.sample.clone(), person.source))
    }
}

pub(super) const READ_AGAIN: &str = "w reads it again.";

/// Say so if the PED file isn't any more what the table goes by.
pub(super) fn changed(view: &VcfView) -> Option<String> {
    let ped = view.said_who().1.filter(|ped| ped.has_changed())?;
    let name = says(RoleSource::Ped, Some(ped));
    Some(format!("{name} has changed since. {READ_AGAIN}"))
}

/// Who says who is who, in a few words.
fn says(source: RoleSource, ped: Option<&PedFile>) -> String {
    match source {
        RoleSource::Asked => "you".to_owned(),
        RoleSource::Header => "the file’s header".to_owned(),
        RoleSource::Ped => ped.and_then(|ped| ped.path().file_name()).map_or_else(
            || "the PED file".to_owned(),
            |name| shown_path(Path::new(name)),
        ),
    }
}

/// All who say it, for the line over the table.
pub(super) fn sources(view: &VcfView) -> Option<String> {
    let people = view.people()?;
    let mut all: Vec<_> = people.persons().iter().map(|one| one.source).collect();
    all.sort_by_key(|source| *source == RoleSource::Asked);
    all.dedup();
    let ped = view.said_who().1;
    let all: Vec<_> = all.into_iter().map(|source| says(source, ped)).collect();
    Some(all.join(" and "))
}

pub(super) fn draw(who: &Who, file: &File, page: &mut Page<'_>) {
    page.title("Who is who", &file.name);
    let wide = page.width() - 2;
    let text = "Say it, and the table names them. Circles then show who carries what.";
    page.put(1, 1, &cut(text, wide), QUIET);
    let longest = who.samples.iter().map(|name| width(&clean(name))).max();
    let answers = longest.unwrap_or(0).clamp(18, 32);
    let mut y = 2;
    for (at, line) in who.lines.iter().enumerate() {
        // A family, a blank line, and a tumor.
        y += 1 + usize::from(*line == Line::Of(Role::Tumor));
        let (name, answer, source) = match line {
            Line::Ped => {
                let ped = who.ped().map(|ped| says(RoleSource::Ped, Some(ped)));
                ("PED file", ped, String::new())
            }
            Line::Sex => {
                let sex = who.roles.sex.or(who.found.roles().sex);
                let sex = sex.map(|sex| match sex {
                    Sex::Female => "a girl".to_owned(),
                    Sex::Male => "a boy".to_owned(),
                });
                let source = if who.roles.sex.is_some() {
                    "by you"
                } else {
                    ""
                };
                ("The child is", sex, source.to_owned())
            }
            Line::Of(role) => {
                let name = match role {
                    Role::Child => "Child",
                    Role::Father => "Father",
                    Role::Mother => "Mother",
                    Role::Tumor => "Tumor",
                    Role::Normal => "Normal",
                };
                let (sample, source) = who.shown(*role).unzip();
                let source = source.map(|one| format!("by {}", says(one, who.ped())));
                (name, sample, source.unwrap_or_default())
            }
        };
        let is_open = answer.is_none();
        let answer = answer.unwrap_or_else(|| "not said".to_owned());
        page.put(3, y, name, PLAIN);
        let style = if is_open { QUIET } else { BOLD };
        page.put(18, y, &cut(&answer, answers), style);
        page.put(20 + answers + 1, y, &source, QUIET);
        if at == who.cursor.mark {
            page.put(16, y, "‹", PLAIN);
            page.put(18 + answers + 1, y, "›", PLAIN);
            page.mark(y);
        }
    }
    y += 2;
    let mut says: Vec<(String, _)> = Vec::new();
    if let Some(fault) = &who.fault {
        says.push((fault.clone(), FAULT));
    } else {
        for why in who.found.overruled() {
            says.push((format!("{why} What you say here counts."), DOUBT));
        }
        for one in who.found.unclear() {
            says.push((one.why.to_string(), DOUBT));
        }
    }
    let last = page.room().text() + 2;
    for line in says
        .iter()
        .flat_map(|(text, style)| wrap(text, wide).into_iter().map(|line| (line, *style)))
    {
        if y < last {
            page.put(1, y, &line.0, line.1);
            y += 1;
        }
    }
    page.keys(
        &[
            ("← →", "another sample"),
            ("letters", "find one"),
            ("↑↓", "move"),
            ("Enter", "done"),
            ("Esc", "as before"),
        ],
        "",
    );
}
