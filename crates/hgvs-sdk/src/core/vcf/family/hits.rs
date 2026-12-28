//! Evidence for opposite copies. Store each side once, never the cross product.
use super::super::super::{AnnotationResult, filter::Value};
use super::super::{Column, Row, reply::overlapping};
use super::{AlleleValues, Answer, Copies, Role, Trio, Way, part};
use serde::Serialize;
use std::collections::BTreeMap;

/// Another change in this gene on the child's other copy.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Partner {
    /// One-based variant row, including rows excluded by the filter.
    pub row: usize,
    /// The partner's chromosome, position, REF and ALT, separated by vertical bars.
    pub change: String,
}

/// Only the child's side of the phase set is absent from the ordinary genotype.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Calls {
    set: u32,
    phase: Option<bool>,
}

impl Calls {
    pub(crate) fn read(row: &Row<'_>, alt: usize, child: usize) -> Self {
        let sample = row.sample(child);
        if let Some(set) = sample.get("PS").and_then(|s| s.parse().ok())
            && let Some(gt) = sample.get("GT")
            && let Some((left, _)) = gt.strip_prefix(['|', '/']).unwrap_or(gt).split_once('|')
        {
            return Self {
                set,
                phase: Some(left.parse() == Ok(alt)),
            };
        }
        Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Father,
    Mother,
    Unassigned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    side: Side,
    missing: bool,
}

impl Trio {
    pub(crate) fn child_place(self, sample: Option<usize>) -> Option<usize> {
        self.child.or(sample)
    }

    /// A definite exclusion cannot be rescued by another row, or a missing quality.
    pub(crate) fn origin<'a>(self, allele: &impl AlleleValues<'a>) -> Option<Origin> {
        if !allele.is_alternate() || matches!(allele.value(Column::Alt), Value::Text("*")) {
            return None;
        }
        let ways = part(allele).ways(self.build, self.sex);
        let allowed = |w: &Way| matches!(w, Way::Both | Way::GirlsX);
        if !ways.iter().flatten().any(allowed) {
            return None;
        }
        let child = self.copies(Role::Child, allele);
        let father = self.copies(Role::Father, allele);
        let mother = self.copies(Role::Mother, allele);
        // A father's single X reads as hom. Elsewhere hom rules out a parent.
        if matches!(child, Some(Copies::None | Copies::All))
            || mother == Some(Copies::All)
            || (father == Some(Copies::All) && !ways.contains(&Some(Way::GirlsX)))
        {
            return None;
        }
        let side = match (father, mother) {
            (Some(Copies::None), Some(Copies::One)) => Side::Mother,
            (Some(Copies::One | Copies::All), Some(Copies::None)) => Side::Father,
            _ => Side::Unassigned,
        };
        Some(Origin {
            side,
            missing: child.is_none() || !ways.iter().flatten().all(allowed),
        })
    }
}

#[derive(Debug)]
struct Hit {
    row: usize,
    change: Box<str>,
    group: usize,
    calls: Calls,
    origin: Origin,
    passed: bool,
}

impl Hit {
    /// The index already excludes two known transmissions from the same parent.
    fn compare(&self, other: &Self) -> Answer {
        if self.origin.missing || other.origin.missing {
            return Answer::Unknown;
        }
        let opposite =
            self.origin.side != Side::Unassigned && other.origin.side != Side::Unassigned;
        let phased = self
            .calls
            .phase
            .zip(other.calls.phase)
            .filter(|_| self.calls.set == other.calls.set);
        if let Some((left, right)) = phased {
            if left == right {
                return if opposite {
                    Answer::Unknown
                } else {
                    Answer::No
                };
            }
        } else if !opposite {
            return Answer::Unknown;
        }
        if self.passed && other.passed {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }
}

#[derive(Debug, Default)]
struct Group {
    father: Vec<usize>,
    mother: Vec<usize>,
    uncertain: Vec<usize>,
}

/// A run owns its groups. The reply cache and the file never own pair decisions.
#[derive(Debug, Default)]
pub(crate) struct Hits {
    groups: Vec<Group>,
    by_gene: BTreeMap<(String, String), usize>,
    hits: Vec<Hit>,
}

impl Hits {
    pub(crate) fn add(
        &mut self,
        row: usize,
        origin: Origin,
        calls: Calls,
        answer: Answer,
        shown: Option<&AnnotationResult>,
    ) -> usize {
        let index = self.hits.len();
        let mut group = usize::MAX;
        let mut change = Box::default();
        if let Some(reply) = shown
            && let Some(name) = overlapping(reply).next()
            && !matches!(name.gene.trim(), "" | ".")
            && let Some((chrom, _)) = reply.input.split_once('|')
        {
            group = *self
                .by_gene
                .entry((chrom.to_owned(), name.gene.clone()))
                .or_insert_with(|| {
                    self.groups.push(Group::default());
                    self.groups.len() - 1
                });
            if let Some(g) = self.groups.get_mut(group) {
                match origin.side {
                    Side::Father => &mut g.father,
                    Side::Mother => &mut g.mother,
                    Side::Unassigned => &mut g.uncertain,
                }
                .push(index);
            }
            change = reply.input.trim_start_matches("chr").into();
        }
        self.hits.push(Hit {
            row,
            change,
            group,
            calls,
            origin,
            passed: answer == Answer::Yes,
        });
        index
    }

    /// With no output requested, one proof suffices even for a very large gene.
    pub(crate) fn answer(&self, index: usize, mut partners: Option<&mut Vec<Partner>>) -> Answer {
        let Some(hit) = self.hits.get(index) else {
            return Answer::Unknown;
        };
        let Some(group) = self.groups.get(hit.group) else {
            return Answer::Unknown;
        };
        // Known alleles on the same copy cannot help. Unknown origins still matter:
        // their phase can prove a match, or leave this side unresolved.
        let sides = match hit.origin.side {
            Side::Father => group.mother.iter().chain([].iter()),
            Side::Mother => group.father.iter().chain([].iter()),
            _ => group.father.iter().chain(&group.mother),
        };
        let mut result = Answer::No;
        for other in sides
            .chain(&group.uncertain)
            .filter_map(|i| self.hits.get(*i))
        {
            if hit.change == other.change {
                continue;
            }
            let answer = hit.compare(other);
            if answer == Answer::Yes {
                let Some(out) = partners.as_mut() else {
                    return Answer::Yes;
                };
                out.push(Partner {
                    row: other.row,
                    change: other.change.to_string(),
                });
            }
            result = Answer::any([result, answer]);
        }
        if let Some(out) = partners {
            out.sort_by(|a, b| (a.row, &a.change).cmp(&(b.row, &b.change)))
        }
        result
    }
}
