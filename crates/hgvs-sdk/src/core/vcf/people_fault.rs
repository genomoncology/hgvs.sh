//! What stands between a file and knowing who is who, as data. The sentences for a person at the
//! command are made from it, so both always say the same.

use super::super::words::excerpt;
use super::listed;
use super::people::{Role, Sex, Source};
use serde::Serialize;
use std::fmt;

/// Somebody with a parent in the same file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Child {
    /// The name of the sample in the file.
    pub sample: String,
    /// If a PED file says it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    /// The PED file marks the child as affected.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub affected: bool,
}

/// What one source says about somebody: a role, a sex, or who a parent is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statement {
    /// Who says so.
    pub source: Source,
    /// What the person is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// Whose father, mother or child, if it isn't the family that was asked about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// The person's sex.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<Sex>,
    /// The name of the parent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Statement {
    fn new(source: Source) -> Self {
        Self {
            source,
            role: None,
            of: None,
            sex: None,
            name: None,
        }
    }

    pub(super) fn role(source: Source, role: Role) -> Self {
        Self {
            role: Some(role),
            ..Self::new(source)
        }
    }

    pub(super) fn role_of(source: Source, role: Role, of: &str) -> Self {
        Self {
            of: Some(of.to_owned()),
            ..Self::role(source, role)
        }
    }

    pub(super) fn sex(source: Source, sex: Sex) -> Self {
        Self {
            sex: Some(sex),
            ..Self::new(source)
        }
    }

    pub(super) fn name(source: Source, name: &str) -> Self {
        Self {
            name: Some(name.to_owned()),
            ..Self::new(source)
        }
    }

    /// The statement and who makes it. `parent` is whom a name stands for.
    fn text(&self, parent: Option<Role>) -> String {
        let what = match (self.role, &self.of, self.sex, &self.name) {
            (Some(Role::Child), Some(of), ..) => format!("a child of '{}'", excerpt(of)),
            (Some(role), Some(of), ..) => format!("the {} of '{}'", role.name(), excerpt(of)),
            (Some(role), ..) => format!("the {}", role.name()),
            (_, _, Some(sex), _) => sex.name().to_owned(),
            (.., Some(name)) => format!("'{}'", excerpt(name)),
            _ => String::new(),
        };
        let by = match (self.source, self.role.or(parent)) {
            (Source::Asked, None) => "--sex".to_owned(),
            (source, role) => source.says(role.unwrap_or(Role::Child)),
        };
        format!("{what} by {by}")
    }
}

/// `parent` is whom a name stands for.
fn both([one, other]: &[Statement; 2], parent: Option<Role>) -> String {
    format!("{} and {}", one.text(parent), other.text(parent))
}

/// Why nobody can say who is who. Each has a code and what it names. Its text is the command's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum PeopleFault {
    /// The file has no sample with this name.
    NoSuchSample {
        /// The name.
        name: String,
        /// The file's samples.
        samples: Vec<String>,
    },
    /// Several samples of the file have this name.
    SameName {
        /// The name.
        name: String,
        /// How many.
        count: usize,
    },
    /// One sample can't be two people.
    TwoRoles {
        /// The name of the sample.
        name: String,
        /// Both roles.
        roles: [Role; 2],
    },
    /// The PED file has somebody as a father and as a mother.
    FatherAndMother {
        /// The name.
        name: String,
    },
    /// The PED file has no line for the child.
    PedLacksChild {
        /// The name of the child.
        name: String,
    },
    /// The PED file is about others.
    PedOfOthers {
        /// The file's samples.
        samples: Vec<String>,
    },
    /// Two statements about one person don't fit together.
    RolesDiffer {
        /// The person's name.
        name: String,
        /// Both statements.
        says: Box<[Statement; 2]>,
    },
    /// A child has two fathers or two mothers.
    ParentsDiffer {
        /// The name of the child.
        child: String,
        /// Which parent it is.
        role: Role,
        /// Both names.
        says: Box<[Statement; 2]>,
    },
    /// Several lines are about this person, and they differ.
    LinesDiffer {
        /// The name.
        name: String,
        /// Where the lines are.
        source: Source,
    },
    /// A sex is given, and nothing says who the child is.
    SexWithoutChild,
    /// Nothing says who has this role.
    NotSaid {
        /// The role.
        role: Role,
    },
    /// The header gives somebody this role and doesn't know everybody in the file. So it may be
    /// about another file, and doesn't count.
    HeaderLacks {
        /// The role.
        role: Role,
        /// Who has it in the header.
        name: String,
        /// The samples that the header doesn't know.
        samples: Vec<String>,
    },
    /// A person has to choose the child.
    SeveralChildren {
        /// Who names them.
        source: Source,
        /// All of them.
        children: Vec<Child>,
    },
    /// The child's line names no such parent.
    ParentNotNamed {
        /// Which parent is missing.
        role: Role,
        /// The name of the child.
        child: String,
        /// Where the line is.
        source: Source,
    },
    /// Whoever has the role has no sample in the file.
    NotInFile {
        /// The role.
        role: Role,
        /// Who has it.
        names: Vec<String>,
        /// Who says so.
        source: Source,
    },
    /// A source names somebody for the role who can't have it.
    CannotBe {
        /// The role.
        role: Role,
        /// The name.
        name: String,
        /// Who says so.
        source: Source,
        /// What is in the way.
        why: Box<PeopleFault>,
    },
    /// The header names several for one role.
    SeveralNamed {
        /// The role.
        role: Role,
        /// The samples.
        names: Vec<String>,
    },
    /// The question reads one sample's values, and the file has several samples.
    SeveralSamples {
        /// What reads them: `filter`, `sort` or `table`.
        reader: &'static str,
        /// The file's samples.
        samples: Vec<String>,
    },
    /// A field without a name in front could be the child's or the tumor's.
    ChildOrTumor {
        /// The field.
        field: String,
    },
    /// The file is PLINK 2's, with other columns.
    PedPsam {
        /// The number of the line, from 1.
        line: usize,
    },
    /// A line of the PED file has fewer than six columns.
    PedColumns {
        /// The number of the line, from 1.
        line: usize,
        /// How many it has.
        count: usize,
    },
    /// A line of the PED file names no person.
    PedNoName {
        /// The number of the line, from 1.
        line: usize,
    },
    /// The PED file has no lines about people.
    PedEmpty,
}

const PED_COLUMNS: &str = "family, person, father, mother, sex and affected";

impl PeopleFault {
    /// Whether two that say something disagree. Else a name is wrong or missing.
    pub fn is_conflict(&self) -> bool {
        matches!(
            self,
            Self::FatherAndMother { .. }
                | Self::RolesDiffer { .. }
                | Self::ParentsDiffer { .. }
                | Self::LinesDiffer { .. }
        )
    }

    pub(super) fn not_in_file(role: Role, names: &[String], source: Source) -> Self {
        Self::NotInFile {
            role,
            names: names.to_vec(),
            source,
        }
    }

    pub(super) fn parents_differ(child: &str, role: Role, says: [Statement; 2]) -> Self {
        Self::ParentsDiffer {
            child: child.to_owned(),
            role,
            says: Box::new(says),
        }
    }

    pub(super) fn roles_differ(name: &str, says: [Statement; 2]) -> Self {
        Self::RolesDiffer {
            name: name.to_owned(),
            says: Box::new(says),
        }
    }
}

impl fmt::Display for PeopleFault {
    #[expect(clippy::too_many_lines, reason = "One sentence for each.")]
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchSample { name, samples } if samples.is_empty() => write!(
                out,
                "This file has no sample '{}'. It has no samples at all.",
                excerpt(name)
            ),
            Self::NoSuchSample { name, samples } => write!(
                out,
                "This file has no sample '{}'. It has {}.",
                excerpt(name),
                listed(samples)
            ),
            Self::SameName { name, count } => write!(
                out,
                "This file has {count} samples named '{}'. Give each its own name.",
                excerpt(name)
            ),
            Self::TwoRoles {
                name,
                roles: [one, other],
            } => write!(
                out,
                "'{}' is both the {} and the {}. Each needs a sample of its own.",
                excerpt(name),
                one.name(),
                other.name()
            ),
            Self::FatherAndMother { name } => write!(
                out,
                "'{}' is a father and a mother in the PED file. Correct one of them.",
                excerpt(name)
            ),
            Self::PedLacksChild { name } => {
                write!(out, "The PED file has no line for '{}'.", excerpt(name))
            }
            Self::PedOfOthers { samples } => write!(
                out,
                "The PED file names none of this file's samples: {}.",
                listed(samples)
            ),
            Self::RolesDiffer {
                name,
                says,
            } => write!(
                out,
                "'{}' is {}. Correct one of them.",
                excerpt(name),
                both(says, None)
            ),
            Self::ParentsDiffer {
                child,
                role,
                says,
            } => write!(
                out,
                "The {} of '{}' is {}. Correct one of them.",
                role.name(),
                excerpt(child),
                both(says, Some(*role))
            ),
            Self::LinesDiffer { name, source } => write!(
                out,
                "{} has several lines for '{}', and they differ.",
                source.begins(),
                excerpt(name)
            ),
            Self::SexWithoutChild => out.write_str(
                "The sex is the child's, and nothing says who the child is. Add --child NAME, or --ped FILE.",
            ),
            Self::NotSaid { role } => write!(out, "Nothing says who the {} is.", role.name()),
            Self::HeaderLacks {
                role,
                name,
                samples,
            } => write!(
                out,
                "The file's header names '{}' as the {} and says nothing about {}.",
                excerpt(name),
                role.name(),
                listed(samples)
            ),
            Self::SeveralChildren { source, children } => {
                let names = children.iter().map(|child| child.sample.clone());
                write!(
                    out,
                    "{} names {} children who are in this file: {}.",
                    source.begins(),
                    children.len(),
                    listed(&names.collect::<Vec<_>>())
                )
            }
            Self::ParentNotNamed {
                role,
                child,
                source,
            } => write!(
                out,
                "{} names no {} for '{}'.",
                source.begins(),
                role.name(),
                excerpt(child)
            ),
            Self::NotInFile {
                role,
                names,
                source,
            } => write!(
                out,
                "{} names '{}' as the {}, and no sample has that name.",
                source.begins(),
                excerpt(&listed(names)),
                role.name()
            ),
            Self::CannotBe {
                role,
                name,
                source,
                why,
            } => write!(
                out,
                "{} names '{}' as the {}. {why}",
                source.begins(),
                excerpt(name),
                role.name()
            ),
            Self::SeveralNamed { role, names } => write!(
                out,
                "The file's header names {} {}s: {}.",
                names.len(),
                role.name(),
                listed(names)
            ),
            Self::SeveralSamples { reader, samples } => write!(
                out,
                "This file has {} samples: {}. The {reader} reads one sample's values, so add --sample NAME.",
                samples.len(),
                listed(samples)
            ),
            Self::ChildOrTumor { field } => write!(
                out,
                "This file has a child and a tumor, and {field} could be either's. Write child.{field} or tumor.{field}, or add --sample NAME."
            ),
            Self::PedPsam { line } => write!(
                out,
                "Line {line} of the PED file is the header of a PLINK 2 .psam file. Write a .fam with plink2 --psam FILE --make-just-fam. Or delete that line if the columns are {PED_COLUMNS}, in this order."
            ),
            Self::PedColumns { line, count } => write!(
                out,
                "Line {line} of the PED file has {count} column{}. It needs six: {PED_COLUMNS}. If the family is missing, put one in front, such as FAM. Only if the last is missing, add a 0 at the end.",
                if *count == 1 { "" } else { "s" }
            ),
            Self::PedNoName { line } => write!(
                out,
                "Line {line} of the PED file names no person. Its columns are {PED_COLUMNS}."
            ),
            Self::PedEmpty => out.write_str("The PED file names nobody."),
        }
    }
}

impl std::error::Error for PeopleFault {}
