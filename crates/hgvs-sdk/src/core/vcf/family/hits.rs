//! Evidence for opposite copies. Store each side once, never the cross product.
use super::super::super::{AnnotationResult, filter::Value};
use super::super::{Column, Row, reply::overlapping};
use super::{AlleleValues, Answer, Copies, Role, Trio, Way, part};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc};

/// Another change in this gene on the child's other copy.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Partner {
    /// One-based variant row, including rows excluded by the filter.
    pub row: usize,
    /// The partner's chromosome, position, REF and ALT, separated by vertical bars.
    pub change: String,
    /// A shared gene when either change overlaps more than one gene.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gene: Option<String>,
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
pub(crate) enum Side {
    Father,
    Mother,
    Unassigned,
    /// A parent has two copies, which rules out a partner in another row.
    Row,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    pub(crate) side: Side,
    missing: bool,
}

impl Trio {
    pub(crate) fn child_place(self, sample: Option<usize>) -> Option<usize> {
        self.child.or(sample)
    }

    /// A definite exclusion cannot be rescued by another row, or a missing quality.
    pub(crate) fn origin<'a>(self, allele: &impl AlleleValues<'a>) -> Option<Origin> {
        let Value::Text(alt) = allele.value(Column::Alt) else {
            return None;
        };
        // None of these is a change of its own.
        if matches!(alt, "*" | "<*>" | "<NON_REF>") {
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
        if matches!(child, Some(Copies::None | Copies::All)) {
            return None;
        }
        let side = match (father, mother) {
            // A father's single X reads as hom. Elsewhere hom rules out a parent.
            (_, Some(Copies::All)) => Side::Row,
            (Some(Copies::All), _) if !ways.contains(&Some(Way::GirlsX)) => Side::Row,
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
        // GT names one allele for each copy.
        let beside = self.row == other.row;
        let opposite = beside
            || (self.origin.side != Side::Unassigned && other.origin.side != Side::Unassigned);
        let phased = self
            .calls
            .phase
            .zip(other.calls.phase)
            .filter(|_| !beside && self.calls.set == other.calls.set);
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
    gene: Arc<str>,
    father: Vec<usize>,
    mother: Vec<usize>,
    uncertain: Vec<usize>,
    row: Vec<usize>,
}

impl Group {
    // Same-parent transmissions cannot help. Phase can still settle an unknown origin.
    fn candidates(&self, side: Side) -> impl Iterator<Item = &usize> {
        let known = match side {
            Side::Father => self.mother.iter().chain([].iter()),
            Side::Mother => self.father.iter().chain([].iter()),
            Side::Unassigned => self.father.iter().chain(&self.mother),
            Side::Row => return [].iter().chain([].iter()).chain([].iter()),
        };
        known.chain(&self.uncertain)
    }
}

/// A run owns its groups. The reply cache and the file never own pair decisions.
#[derive(Debug, Default)]
pub(crate) struct Hits {
    groups: Vec<Group>,
    by_gene: BTreeMap<String, BTreeMap<Arc<str>, usize>>,
    // A single gene needs only Hit::group. Keep a list only for multi-gene hits.
    overlaps: BTreeMap<usize, Vec<usize>>,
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
        let mut first = usize::MAX;
        let mut change = Box::default();
        if let Some(reply) = shown
            && let Some((chrom, _)) = reply.input.split_once('|')
        {
            let genes = overlapping(reply)
                .map(|name| &name.gene)
                .chain(reply.genes_without_canonical.iter().flatten());
            let by_name = self.by_gene.entry(chrom.to_owned()).or_default();
            for gene in genes.filter(|g| !matches!(g.trim(), "" | ".")) {
                let id = match by_name.get(gene.as_str()) {
                    Some(&id) => id,
                    None => {
                        let id = self.groups.len();
                        let gene: Arc<str> = gene.as_str().into();
                        by_name.insert(gene.clone(), id);
                        self.groups.push(Group {
                            gene,
                            ..Group::default()
                        });
                        id
                    }
                };
                let Some(group) = self.groups.get_mut(id) else {
                    continue;
                };
                let side = match origin.side {
                    Side::Father => &mut group.father,
                    Side::Mother => &mut group.mother,
                    Side::Unassigned => &mut group.uncertain,
                    Side::Row => &mut group.row,
                };
                // Several transcripts can name the same gene.
                if side.last() != Some(&index) {
                    side.push(index);
                    if first == usize::MAX {
                        first = id;
                    } else {
                        self.overlaps
                            .entry(index)
                            .or_insert_with(|| vec![first])
                            .push(id);
                    }
                }
            }
            change = reply.input.trim_start_matches("chr").into();
        }
        self.hits.push(Hit {
            row,
            change,
            group: first,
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
        if hit.group == usize::MAX {
            return Answer::Unknown;
        }
        let groups = self
            .overlaps
            .get(&index)
            .map_or(std::slice::from_ref(&hit.group), Vec::as_slice);
        // The hits of a row follow each other.
        let beside = |i: &usize| self.hits.get(*i).is_some_and(|other| other.row == hit.row);
        let row = (0..index).rev().take_while(beside);
        let row: Vec<_> = row.chain((index + 1..).take_while(beside)).collect();
        let mut result = Answer::No;
        for id in groups {
            let Some(group) = self.groups.get(*id) else {
                continue;
            };
            let row = row.iter().filter(|i| match self.overlaps.get(i) {
                Some(groups) => groups.contains(id),
                None => self.hits.get(**i).is_some_and(|other| other.group == *id),
            });
            let others = group.candidates(hit.origin.side).filter(|i| !beside(i));
            for i in row.chain(others) {
                let Some(other) = self.hits.get(*i) else {
                    continue;
                };
                if hit.change == other.change {
                    continue;
                }
                let answer = hit.compare(other);
                if answer == Answer::Yes {
                    let Some(out) = partners.as_mut() else {
                        return Answer::Yes;
                    };
                    // Use the earliest shared group in the index on both sides.
                    let others = self.overlaps.get(i);
                    if let Some(shared) = others
                        && groups.iter().any(|g| g < id && shared.contains(g))
                    {
                        continue;
                    }
                    out.push(Partner {
                        row: other.row,
                        change: other.change.to_string(),
                        gene: (groups.len() > 1 || others.is_some())
                            .then(|| group.gene.to_string()),
                    });
                }
                result = Answer::any([result, answer]);
            }
        }
        if let Some(out) = partners {
            out.sort_by(|a, b| (a.row, &a.change).cmp(&(b.row, &b.change)))
        }
        result
    }
}
