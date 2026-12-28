//! Who is who in a file: a child with its parents, or a tumor with its normal.
//!
//! Only a person, a PED file or the header says so. The order of the columns and a name such as
//! `TUMOR` prove nothing, and a wrong guess would give a wrong answer that looks right.

use super::super::words::excerpt;
use super::people_fault::{Child, PeopleFault, Statement};
use super::{Header, listed};
use serde::{Deserialize, Serialize};

/// What somebody is in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The child whose parents may be there too.
    Child,
    /// The child's father.
    Father,
    /// The child's mother.
    Mother,
    /// The tumor.
    Tumor,
    /// The healthy tissue of the person with the tumor.
    Normal,
}

impl Role {
    /// Every role, in the order that a page or a summary lists them.
    pub const ALL: [Self; 5] = [
        Self::Child,
        Self::Father,
        Self::Mother,
        Self::Tumor,
        Self::Normal,
    ];

    /// The word for it, which is also the option's name and what stands before the dot in a filter.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Child => "child",
            Self::Father => "father",
            Self::Mother => "mother",
            Self::Tumor => "tumor",
            Self::Normal => "normal",
        }
    }
}

/// The sex of a child. It decides how X and Y are passed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sex {
    /// One X and one Y.
    Male,
    /// Two X.
    Female,
}

impl Sex {
    /// As a PED file writes it. Anything else says that nobody knows.
    fn parse(text: &str) -> Option<Self> {
        let is = |names: [&str; 3]| names.iter().any(|name| text.eq_ignore_ascii_case(name));
        if is(["1", "m", "male"]) {
            Some(Self::Male)
        } else if is(["2", "f", "female"]) {
            Some(Self::Female)
        } else {
            None
        }
    }

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Male => "male",
            Self::Female => "female",
        }
    }
}

/// Who says that a sample has a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The person who asks, with an option such as `--child`.
    Asked,
    /// The PED file.
    Ped,
    /// The header of the VCF.
    Header,
}

/// What a person says about who is who.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Roles {
    /// The child's sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<String>,
    /// The father's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub father: Option<String>,
    /// The mother's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mother: Option<String>,
    /// The tumor's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tumor: Option<String>,
    /// The normal's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<String>,
    /// The child's sex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    /// All of this counts whatever a PED file and the header say. They still fill what it leaves
    /// open. Without this, what doesn't agree is a fault.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overrule: bool,
}

impl Roles {
    /// Use these samples for the tumor and its matched normal.
    pub fn tumor_normal(tumor: &str, normal: &str) -> Self {
        Self {
            tumor: Some(tumor.into()),
            normal: Some(normal.into()),
            ..Self::default()
        }
    }

    pub(super) fn get(&self, role: Role) -> Option<&str> {
        let sample = match role {
            Role::Child => &self.child,
            Role::Father => &self.father,
            Role::Mother => &self.mother,
            Role::Tumor => &self.tumor,
            Role::Normal => &self.normal,
        };
        sample.as_deref()
    }
}

/// One person and the parents, as a PED file or a header has them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Relative {
    name: String,
    father: Option<String>,
    mother: Option<String>,
    sex: Option<Sex>,
}

impl Relative {
    fn parent(&self, role: Role) -> Option<&str> {
        match role {
            Role::Father => self.father.as_deref(),
            Role::Mother => self.mother.as_deref(),
            _ => None,
        }
    }
}

/// What a header says about who is who.
#[derive(Clone, Debug, Default)]
pub(super) struct Told {
    families: Vec<Relative>,
    tumors: Vec<String>,
    normals: Vec<String>,
}

impl Told {
    /// Both declarations must still point at the two columns of this file.
    pub(super) fn pair(&self, one: &str, two: &str) -> bool {
        matches!((&self.tumors[..], &self.normals[..]), ([t], [n]) if
            (t == one && n == two) || (t == two && n == one))
    }

    /// `##PEDIGREE=<ID=KID,Father=DAD,Mother=MUM>`. Before VCF 4.3 the first key was `Child`. A line
    /// with `Original` says that one sample comes from another, but not that it is a tumor: the
    /// standard writes healthy tissue in the same way.
    pub(super) fn pedigree(&mut self, fields: &[(&str, &str)]) {
        let get = |wanted: &str| {
            let mut fields = fields.iter();
            let field = fields.find(|(key, _)| key.eq_ignore_ascii_case(wanted));
            field.map(|(_, value)| (*value).to_owned())
        };
        let (father, mother) = (get("Father"), get("Mother"));
        let Some(name) = get("ID").or_else(|| get("Child")) else {
            return;
        };
        if father.is_some() || mother.is_some() {
            self.families.push(Relative {
                name,
                father,
                mother,
                sex: None,
            });
        }
    }

    /// The samples that no line gives a role. If there are any, the file was put together from
    /// several, or its samples got new names, and the header is about another file.
    fn strangers(&self, samples: &[String]) -> Vec<String> {
        let has_role = |sample: &&String| {
            let mut pair = self.tumors.iter().chain(&self.normals);
            pair.any(|name| name == *sample)
                || self.families.iter().any(|line| {
                    let parents = [&line.father, &line.mother].into_iter().flatten();
                    parents.chain([&line.name]).any(|name| name == *sample)
                })
        };
        let strangers = samples.iter().filter(|sample| !has_role(sample));
        strangers.cloned().collect()
    }

    /// Mutect2's `##tumor_sample=T1` and `##normal_sample=N1`.
    pub(super) fn sample(&mut self, role: Role, name: &str) {
        let names = match role {
            Role::Tumor => &mut self.tumors,
            _ => &mut self.normals,
        };
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
}

/// A PED file: a line for each person, with the family, the person, the father, the mother, the sex
/// and whether the person is affected. A line without the last could as well lack the family, and then everybody would count
/// for somebody else.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Ped {
    people: Vec<Relative>,
    affected: Vec<String>,
}

impl std::fmt::Debug for Ped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ped")
            .field("people", &self.people.len())
            .field("affected", &self.affected.len())
            .finish()
    }
}

impl Ped {
    /// Read the text of the file. Its columns stand between tabs, or else between spaces.
    ///
    /// ```
    /// use hgvs_sh::vcf::Ped;
    ///
    /// assert!(Ped::parse("FAM KID DAD MUM 1 2\nFAM DAD 0 0 1 1\nFAM MUM 0 0 2 1\n").is_ok());
    /// let fault = Ped::parse("KID DAD MUM").unwrap_err();
    /// assert_eq!(
    ///     fault.to_string(),
    ///     "Line 1 of the PED file has 3 columns. It needs six: family, person, father, mother, sex and affected. If the family is missing, put one in front, such as FAM. Only if the last is missing, add a 0 at the end."
    /// );
    /// ```
    pub fn parse(text: &str) -> Result<Self, PeopleFault> {
        let mut ped = Self::default();
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (number, line) in text.lines().enumerate() {
            if matches!(line.split_whitespace().next(), Some("#FID" | "#IID")) {
                return Err(PeopleFault::PedPsam { line: number + 1 });
            }
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            // A tab in front stands after a family without a name. One at the end is no column.
            let line = line.trim_end();
            let cells: Vec<_> = if line.contains('\t') {
                line.split('\t').map(str::trim).collect()
            } else {
                line.split_whitespace().collect()
            };
            let [_, name, father, mother, sex, affected, ..] = cells.as_slice() else {
                return Err(PeopleFault::PedColumns {
                    line: number + 1,
                    count: cells.len(),
                });
            };
            let named = |name: &str| (!matches!(name, "" | "0")).then(|| name.to_owned());
            let Some(name) = named(name) else {
                return Err(PeopleFault::PedNoName { line: number + 1 });
            };
            if *affected == "2" {
                ped.affected.push(name.clone());
            }
            ped.people.push(Relative {
                name,
                father: named(father),
                mother: named(mother),
                sex: Sex::parse(sex),
            });
        }
        // Of several equal lines the first counts.
        let mut seen = std::collections::BTreeSet::new();
        let is_first: Vec<_> = ped.people.iter().map(|one| seen.insert(one)).collect();
        let mut is_first = is_first.into_iter();
        ped.people.retain(|_| is_first.next().unwrap_or(true));
        if ped.people.is_empty() {
            return Err(PeopleFault::PedEmpty);
        }
        Ok(ped)
    }

    /// Whether it says who the father or the mother of one of these samples is, and that is
    /// another of them.
    pub fn has_family(&self, samples: &[String]) -> bool {
        let is_here = |name: &String| samples.contains(name);
        self.people.iter().any(|person| {
            let mut parents = [&person.father, &person.mother].into_iter().flatten();
            is_here(&person.name) && parents.any(is_here)
        })
    }

    /// Somebody whom the lines of these samples name as a father and as a mother.
    fn both_parents(&self, samples: &[String]) -> Option<&str> {
        let here = |person: &&Relative| samples.contains(&person.name);
        let mothers = || self.people.iter().filter(here).map(|person| &person.mother);
        let mut fathers = self.people.iter().filter(here).map(|person| &person.father);
        let both = fathers.find(|name| name.is_some() && mothers().any(|other| other == *name));
        both.and_then(Option::as_deref)
    }
}

/// One person of a file, and who says so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    /// What the person is.
    pub role: Role,
    /// The name of the sample in the file.
    pub sample: String,
    /// For a child whose sex is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    /// Who says so.
    pub source: Source,
    /// The PED file marks the person as affected.
    #[serde(skip)]
    pub affected: bool,
    /// The place of the sample in the file, counting from 0.
    #[serde(skip)]
    pub place: usize,
}

impl Person {
    /// Who this is and who says so. `fields` are those that are this person's although no name
    /// stands in front of them.
    pub(super) fn note(&self, fields: &[&str]) -> String {
        let (role, sample) = (self.role.name(), excerpt(&self.sample));
        let source = self.source.says(self.role);
        match fields.split_last() {
            None => format!("{role} is sample {sample}, from {source}."),
            Some((only, [])) => {
                format!("{only} is the {role}'s: sample {sample}, from {source}.")
            }
            Some((last, others)) => format!(
                "{} and {last} are the {role}'s: sample {sample}, from {source}.",
                others.join(", ")
            ),
        }
    }
}

/// Why a role isn't filled, although a source says something about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unclear {
    /// The role.
    pub role: Role,
    /// What is in the way.
    pub why: PeopleFault,
}

/// Who is who in one file, as far as somebody says so.
#[derive(Clone, Default)]
pub struct People {
    persons: Vec<Person>,
    unclear: Vec<Unclear>,
    overruled: Vec<PeopleFault>,
    children: Vec<Child>,
    samples: Vec<String>,
    /// What a person says counts more than the others.
    overrules: bool,
}

impl std::fmt::Debug for People {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("People")
            .field("samples", &self.samples.len())
            .field("persons", &self.persons.len())
            .field("unclear", &self.unclear.len())
            .field("overruled", &self.overruled.len())
            .field("children", &self.children.len())
            .field("overrules", &self.overrules)
            .finish()
    }
}

/// A role that the header may give, with the names it has for it and for the opposite role.
struct ByHeader<'a> {
    role: Role,
    names: &'a [String],
    others: &'a [String],
}

/// The families of a PED file or of a header.
struct Families<'a> {
    source: Source,
    people: &'a [Relative],
    affected: &'a [String],
}

/// A source's word on the child's parents.
struct Parent {
    role: Role,
    name: String,
    source: Source,
}

impl People {
    /// Put together what a person, a PED file and the header say, in this order. The header alone
    /// never makes this fail: a role that it leaves open or gets wrong stays unfilled.
    pub fn find(header: &Header, ped: Option<&Ped>, asked: &Roles) -> Result<Self, PeopleFault> {
        let mut people = Self {
            samples: header.samples().to_vec(),
            overrules: asked.overrule,
            ..Self::default()
        };
        for role in Role::ALL {
            if let Some(name) = asked.get(role) {
                people.add(role, name, Source::Asked)?;
            }
        }
        if let Some(name) = ped.and_then(|ped| ped.both_parents(&people.samples)) {
            people.conflict(PeopleFault::FatherAndMother {
                name: name.to_owned(),
            })?;
        }
        let affected = ped.map_or(&[][..], |ped| &ped.affected);
        let ped = ped.map(|ped| Families {
            source: Source::Ped,
            people: &ped.people,
            affected,
        });
        if let Some(ped) = &ped {
            people.check_ped(ped)?;
        }
        let told = header.told();
        let strangers = told.strangers(&people.samples);
        let families = ped.into_iter().chain([Families {
            source: Source::Header,
            people: &told.families,
            affected: &[],
        }]);
        let families: Vec<_> = families.collect();
        people.children = people.find_children(&families, &strangers);
        for family in &families {
            people.add_child(family, &strangers)?;
        }
        people.check_child(&families)?;
        people.add_parents(&families)?;
        people.add_sex(&families, asked.sex)?;
        for (role, names, others) in [
            (Role::Tumor, &told.tumors, &told.normals),
            (Role::Normal, &told.normals, &told.tumors),
        ] {
            let told = ByHeader {
                role,
                names,
                others,
            };
            people.add_told(&told, &strangers)?;
        }
        for person in &mut people.persons {
            person.affected = affected.contains(&person.sample);
        }
        let persons = &people.persons;
        let is_open = |unclear: &Unclear| persons.iter().all(|person| person.role != unclear.role);
        people.unclear.retain(is_open);
        Ok(people)
    }

    /// Everybody who has a parent in the file, by the PED file or else by the header. The child is
    /// one of them, unless a person says otherwise.
    pub fn children(&self) -> &[Child] {
        &self.children
    }

    /// The roles that a source says something about and that nobody has.
    pub fn unclear(&self) -> &[Unclear] {
        &self.unclear
    }

    /// What the PED file or the header says that doesn't count, because a person's word counts more.
    /// Without that word each of them stops here.
    pub fn overruled(&self) -> &[PeopleFault] {
        &self.overruled
    }

    /// Everybody whose role is known.
    pub fn persons(&self) -> &[Person] {
        &self.persons
    }

    /// The person with this role, if it is known.
    pub fn get(&self, role: Role) -> Option<&Person> {
        self.persons.iter().find(|person| person.role == role)
    }

    /// Everybody whose role is known, as somebody would say it.
    pub fn roles(&self) -> Roles {
        let name = |role| self.get(role).map(|person| person.sample.clone());
        Roles {
            child: name(Role::Child),
            father: name(Role::Father),
            mother: name(Role::Mother),
            tumor: name(Role::Tumor),
            normal: name(Role::Normal),
            sex: self.get(Role::Child).and_then(|person| person.sex),
            overrule: false,
        }
    }

    /// The person with this role, or why nobody has it.
    pub fn need(&self, role: Role) -> Result<&Person, PeopleFault> {
        self.get(role).ok_or_else(|| {
            let mut unclear = self.unclear.iter().filter(|unclear| unclear.role == role);
            let why = unclear.next().map(|unclear| unclear.why.clone());
            why.unwrap_or(PeopleFault::NotSaid { role })
        })
    }

    /// What to do so that the role is known, for the command.
    pub(super) fn how_to_fill(&self, role: Role, why: &PeopleFault) -> String {
        format!(
            "{why} {} This file has {}: {}.",
            self.advice(role),
            match self.samples.len() {
                1 => "1 sample".to_owned(),
                count => format!("{count} samples"),
            },
            listed(&self.samples)
        )
    }

    fn advice(&self, role: Role) -> &'static str {
        let has = |role| self.get(role).is_some();
        match role {
            Role::Child => "Add --child NAME, or --ped FILE.",
            Role::Father if has(Role::Child) => "Add --father NAME.",
            Role::Father => "Add --child NAME and --father NAME, or --ped FILE.",
            Role::Mother if has(Role::Child) => "Add --mother NAME.",
            Role::Mother => "Add --child NAME and --mother NAME, or --ped FILE.",
            Role::Tumor => "Add --tumor NAME.",
            Role::Normal if has(Role::Tumor) => "Add --normal NAME.",
            Role::Normal => "Add --tumor NAME and --normal NAME.",
        }
    }

    /// Stop here, unless a person's word counts more. Then note what it overrules.
    fn conflict(&mut self, fault: PeopleFault) -> Result<(), PeopleFault> {
        if !self.overrules {
            return Err(fault);
        }
        if !self.overruled.contains(&fault) {
            self.overruled.push(fault);
        }
        Ok(())
    }

    fn add(&mut self, role: Role, name: &str, source: Source) -> Result<(), PeopleFault> {
        let place = place_of(&self.samples, name)?;
        if let Some(other) = self.persons.iter().find(|person| person.place == place) {
            return Err(PeopleFault::TwoRoles {
                name: name.to_owned(),
                roles: [other.role, role],
            });
        }
        self.persons.push(Person {
            role,
            sample: name.to_owned(),
            sex: None,
            source,
            affected: false,
            place,
        });
        self.persons.sort_by_key(|person| person.role);
        Ok(())
    }

    /// Say why a role isn't filled, unless it is, or a better source said why.
    fn leave(&mut self, role: Role, why: PeopleFault) {
        if self.get(role).is_none() && !self.unclear.iter().any(|other| other.role == role) {
            self.unclear.push(Unclear { role, why });
        }
    }

    fn has_sample(&self, name: &str) -> bool {
        self.samples.iter().any(|sample| sample == name)
    }

    /// A PED file for other people is most likely the wrong one.
    fn check_ped(&mut self, ped: &Families<'_>) -> Result<(), PeopleFault> {
        let child = self.get(Role::Child).map(|child| child.sample.clone());
        match child {
            Some(name) if !ped.people.iter().any(|person| person.name == name) => {
                self.conflict(PeopleFault::PedLacksChild { name })
            }
            None if !ped
                .people
                .iter()
                .any(|person| self.has_sample(&person.name)) =>
            {
                Err(PeopleFault::PedOfOthers {
                    samples: self.samples.clone(),
                })
            }
            _ => Ok(()),
        }
    }

    /// The people of the file with a parent in it.
    fn children_of(&self, families: &Families<'_>) -> Vec<Child> {
        let mut children: Vec<Child> = Vec::new();
        for person in families.people {
            let mut parents = [&person.father, &person.mother].into_iter().flatten();
            let is_child =
                self.has_sample(&person.name) && parents.any(|name| self.has_sample(name));
            if is_child && !children.iter().any(|child| child.sample == person.name) {
                children.push(Child {
                    sample: person.name.clone(),
                    sex: person.sex,
                    affected: families.affected.contains(&person.name),
                });
            }
        }
        children
    }

    /// Those of the first source that has any. A header that doesn't know everybody has none.
    fn find_children(&self, families: &[Families<'_>], strangers: &[String]) -> Vec<Child> {
        let counts = |family: &&Families<'_>| family.source == Source::Ped || strangers.is_empty();
        let found = families
            .iter()
            .filter(counts)
            .map(|family| self.children_of(family));
        let mut found = found.filter(|children| !children.is_empty());
        found.next().unwrap_or_default()
    }

    /// The one person of the file with a parent in it, if there is just one.
    fn add_child(
        &mut self,
        families: &Families<'_>,
        strangers: &[String],
    ) -> Result<(), PeopleFault> {
        if self.get(Role::Child).is_some() {
            return Ok(());
        }
        let children = self.children_of(families);
        let source = families.source;
        match children.as_slice() {
            [] => {}
            [Child { sample, .. }] => {
                self.check_role(Role::Child, sample, source)?;
                if source == Source::Header && !strangers.is_empty() {
                    self.leave(Role::Child, header_lacks(sample, Role::Child, strangers));
                } else if let Err(why) = self.add(Role::Child, sample, source) {
                    self.leave(Role::Child, why);
                }
            }
            _ => {
                for role in [Role::Child, Role::Father, Role::Mother] {
                    let children = children.clone();
                    self.leave(role, PeopleFault::SeveralChildren { source, children });
                }
            }
        }
        Ok(())
    }

    /// This source gives somebody another place in the family than a person did.
    fn check_role(&mut self, role: Role, name: &str, source: Source) -> Result<(), PeopleFault> {
        let family = [Role::Child, Role::Father, Role::Mother];
        let other = self.persons.iter().find(|person| {
            person.sample == name && person.source == Source::Asked && family.contains(&person.role)
        });
        let other = other.filter(|other| other.role != role);
        let Some(own) = other.map(|other| Statement::role(other.source, other.role)) else {
            return Ok(());
        };
        let says = [own, Statement::role(source, role)];
        self.conflict(PeopleFault::roles_differ(name, says))
    }

    /// Somebody who has a child in the file and no parents is most likely not the child. A person
    /// who means it can name the sample with `--sample`.
    fn check_child(&mut self, families: &[Families<'_>]) -> Result<(), PeopleFault> {
        let asked = |child: &&Person| child.source == Source::Asked;
        let Some(child) = self.get(Role::Child).filter(asked) else {
            return Ok(());
        };
        let child = child.sample.clone();
        let has_parents = |person: &Relative| {
            person.name == child && (person.father.is_some() || person.mother.is_some())
        };
        for family in families {
            if family.people.iter().any(has_parents) {
                return Ok(());
            }
        }
        for family in families {
            for role in [Role::Father, Role::Mother] {
                let is_own = |person: &&Relative| {
                    person.parent(role) == Some(child.as_str()) && self.has_sample(&person.name)
                };
                if let Some(own) = family.people.iter().find(is_own) {
                    self.conflict(PeopleFault::roles_differ(
                        &child,
                        [
                            Statement::role(Source::Asked, Role::Child),
                            Statement::role_of(family.source, role, &own.name),
                        ],
                    ))?;
                }
            }
        }
        Ok(())
    }

    fn add_parents(&mut self, families: &[Families<'_>]) -> Result<(), PeopleFault> {
        let Some(child) = self.get(Role::Child).map(|child| child.sample.clone()) else {
            return Ok(());
        };
        let parents = [Role::Father, Role::Mother];
        let asked = self
            .persons
            .iter()
            .filter(|person| parents.contains(&person.role));
        let mut stated: Vec<_> = asked
            .map(|person| Parent {
                role: person.role,
                name: person.sample.clone(),
                source: person.source,
            })
            .collect();
        for family in families {
            let line = match family.line(&child) {
                Ok(Some(line)) => line,
                Ok(None) => continue,
                Err(why) => {
                    if family.source != Source::Header {
                        self.conflict(why.clone())?;
                    }
                    for role in parents {
                        self.leave(role, why.clone());
                    }
                    continue;
                }
            };
            for role in parents {
                let Some(name) = line.parent(role) else {
                    let why = PeopleFault::ParentNotNamed {
                        role,
                        child: child.clone(),
                        source: family.source,
                    };
                    self.leave(role, why);
                    continue;
                };
                if !self.has_sample(name) {
                    let names = [name.to_owned()];
                    self.leave(role, PeopleFault::not_in_file(role, &names, family.source));
                    if family.source == Source::Header {
                        // A name from before the samples got new ones contradicts nobody.
                        continue;
                    }
                }
                let mut others = stated.iter().filter(|other| other.role == role);
                if let Some(other) = others.find(|other| other.name != name) {
                    let says = [
                        Statement::name(other.source, &other.name),
                        Statement::name(family.source, name),
                    ];
                    let why = PeopleFault::parents_differ(&child, role, says);
                    if other.source != Source::Asked {
                        return Err(why);
                    }
                    self.conflict(why)?;
                    continue;
                }
                self.check_role(role, name, family.source)?;
                if self.get(role).is_none()
                    && let Err(why) = self.add(role, name, family.source)
                {
                    let why = PeopleFault::CannotBe {
                        role,
                        name: name.to_owned(),
                        source: family.source,
                        why: Box::new(why),
                    };
                    self.leave(role, why);
                }
                stated.push(Parent {
                    role,
                    name: name.to_owned(),
                    source: family.source,
                });
            }
        }
        self.check_parents(&child, families)
    }

    /// Nobody is the parent of his own parent, and no father is female.
    fn check_parents(&mut self, child: &str, families: &[Families<'_>]) -> Result<(), PeopleFault> {
        for (role, wrong) in [(Role::Father, Sex::Female), (Role::Mother, Sex::Male)] {
            let Some(parent) = self.get(role).cloned() else {
                continue;
            };
            for family in families {
                let is_parent = |person: &&Relative| person.name == parent.sample;
                for line in family.people.iter().filter(is_parent) {
                    let mut parents = [&line.father, &line.mother].into_iter().flatten();
                    let other = if line.sex == Some(wrong) {
                        Statement::sex(family.source, wrong)
                    } else if parents.any(|name| name == child) {
                        Statement::role_of(family.source, Role::Child, child)
                    } else {
                        continue;
                    };
                    let own = Statement::role(parent.source, role);
                    self.conflict(PeopleFault::roles_differ(&parent.sample, [own, other]))?;
                }
            }
        }
        Ok(())
    }

    fn add_sex(
        &mut self,
        families: &[Families<'_>],
        asked: Option<Sex>,
    ) -> Result<(), PeopleFault> {
        let child = self.get(Role::Child).map(|child| child.sample.clone());
        let Some(child) = child else {
            return match asked {
                Some(_) => Err(PeopleFault::SexWithoutChild),
                None => Ok(()),
            };
        };
        let mut lines = families
            .iter()
            .filter_map(|family| family.line(&child).ok().flatten());
        let told = lines.find_map(|line| line.sex);
        if let (Some(asked), Some(told)) = (asked, told)
            && asked != told
        {
            let says = [
                Statement::sex(Source::Asked, asked),
                Statement::sex(Source::Ped, told),
            ];
            self.conflict(PeopleFault::roles_differ(&child, says))?;
        }
        let mut persons = self.persons.iter_mut();
        if let Some(child) = persons.find(|person| person.role == Role::Child) {
            child.sex = asked.or(told);
        }
        Ok(())
    }

    /// The tumor or the normal, if the header names just one that is in the file and gives everybody
    /// else a role too. An option may name a sample that the header doesn't know.
    fn add_told(&mut self, told: &ByHeader<'_>, strangers: &[String]) -> Result<(), PeopleFault> {
        let ByHeader {
            role,
            names,
            others,
        } = *told;
        if let Some(person) = self.get(role) {
            if !others.contains(&person.sample) || names.contains(&person.sample) {
                return Ok(());
            }
            let other = if role == Role::Tumor {
                Role::Normal
            } else {
                Role::Tumor
            };
            let says = [
                Statement::role(Source::Asked, role),
                Statement::role(Source::Header, other),
            ];
            return self.conflict(PeopleFault::roles_differ(&person.sample, says));
        }
        let here = names.iter().filter(|name| self.has_sample(name));
        let here: Vec<_> = here.cloned().collect();
        let why = match here.as_slice() {
            [] if names.is_empty() => return Ok(()),
            [] => PeopleFault::not_in_file(role, names, Source::Header),
            [name] if !strangers.is_empty() => header_lacks(name, role, strangers),
            [name] => match self.add(role, name, Source::Header) {
                Ok(()) => return Ok(()),
                Err(why) => why,
            },
            _ => PeopleFault::SeveralNamed { role, names: here },
        };
        self.leave(role, why);
        Ok(())
    }
}

/// The header knows this one, but not everybody in the file.
fn header_lacks(name: &str, role: Role, strangers: &[String]) -> PeopleFault {
    PeopleFault::HeaderLacks {
        role,
        name: name.to_owned(),
        samples: strangers.to_vec(),
    }
}

impl Families<'_> {
    /// The line for this person. It fails if there are several that differ.
    fn line(&self, name: &str) -> Result<Option<&Relative>, PeopleFault> {
        let mut lines = self.people.iter().filter(|person| person.name == name);
        let first = lines.next();
        if lines.any(|line| Some(line) != first) {
            return Err(PeopleFault::LinesDiffer {
                name: name.to_owned(),
                source: self.source,
            });
        }
        Ok(first)
    }
}

impl Source {
    /// Who says so, for the middle of a sentence.
    pub(super) fn says(self, role: Role) -> String {
        match self {
            Self::Asked => format!("--{}", role.name()),
            Self::Ped => "the PED file".to_owned(),
            Self::Header => "the file's header".to_owned(),
        }
    }

    /// The same for its beginning. A person's own word needs none.
    pub(super) const fn begins(self) -> &'static str {
        match self {
            Self::Asked => "You",
            Self::Ped => "The PED file",
            Self::Header => "The file's header",
        }
    }
}

/// The place of the sample with this name.
pub(super) fn place_of(samples: &[String], name: &str) -> Result<usize, PeopleFault> {
    let mut places =
        (0..samples.len()).filter(|place| samples.get(*place).is_some_and(|s| s == name));
    match (places.next(), places.count()) {
        (Some(place), 0) => Ok(place),
        (None, _) => Err(PeopleFault::NoSuchSample {
            name: name.to_owned(),
            samples: samples.to_vec(),
        }),
        (Some(_), more) => Err(PeopleFault::SameName {
            name: name.to_owned(),
            count: more + 1,
        }),
    }
}
