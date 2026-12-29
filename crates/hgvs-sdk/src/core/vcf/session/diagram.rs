//! Counts the parts of the circles and the bars of the two charts in one pass.

use super::super::super::filter::{Answer, Filter, MISSING, UNKNOWN, Value};
use super::super::present::{
    ASKS, EFFECT, FAMILY_PARTS, NONE, OTHER, SHARE, TUMOR_PARTS, UNSETTLED,
};
use super::super::{
    CastFault, Column, FamilyWord, Header, Lookup, PeopleFault, Role, Roles, RowFilter, Trio,
};
use super::ask::{Fault, Plans, cast_fault, conditions, read_filter};
use super::kept::{Kept, RowPlace};
use super::replies::{Replies, Wanted};
use super::run::{Place, Run, Watch};
use super::scan::Contents;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Which diagram or chart to count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
    Family,
    TumorNormal,
    Shares,
    Effects,
}

/// Which focal person the two charts describe when a file has both a family and a tumor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramWho {
    Child,
    Tumor,
}

pub(super) const ANY_GT: &str = "genotype = any";
const CARRIED: &str = "in (het, hom)";
const FAMILY_ROLES: &[Role] = &[Role::Child, Role::Father, Role::Mother];
const TUMOR_ROLES: &[Role] = &[Role::Tumor, Role::Normal];
const SHARE_EDGES: [&str; 4] = ["0.005", "0.245", "0.445", "0.645"];
const SPLICE: [&str; 2] = ["splice_donor", "splice_acceptor"];
/// One circle part, chart bar, or unnamed bucket.
/// With `two_hits`, only `whole` and `total` keep their filter because adding a condition retests both partners.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Slice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<&'static str>,
    pub count: usize,
    pub filter: String,
}

fn slice(id: Option<&'static str>, filter: String) -> Slice {
    Slice {
        id,
        count: 0,
        filter,
    }
}

/// Counts for one family question (`new_in_child`, `both_copies`, `x_from_mother` or `two_hits`) by part.
/// With `two_hits`, all question filters are empty because adding a condition retests both partners.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuestionCounts {
    pub id: &'static str,
    pub filter: String,
    pub well_read_filter: String,
    pub not_well_read_filter: String,
    pub without_a_reading_filter: String,
    pub unknown_filter: String,
    pub count: usize,
    pub well_read: usize,
    pub not_well_read: usize,
    pub without_a_reading: usize,
    pub unknown: usize,
    pub by_part: BTreeMap<&'static str, usize>,
    pub well_read_by_part: BTreeMap<&'static str, usize>,
    pub unknown_by_part: BTreeMap<&'static str, usize>,
}

/// Final or partial counts for circles or chart bars.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum DiagramData {
    #[serde(rename_all = "camelCase")]
    Circles {
        /// Failed lookups needed for these counts.
        #[serde(skip_serializing_if = "super::is_zero")]
        failed: usize,
        whole: Slice,
        parts: Vec<Slice>,
        unsettled: Slice,
        none: Slice,
        #[serde(skip_serializing_if = "Option::is_none")]
        questions: Option<Vec<QuestionCounts>>,
        /// Why two_hits was left out of the family questions.
        #[serde(skip_serializing_if = "Option::is_none")]
        two_hits_omitted: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        passed_tumor_only: Option<Slice>,
    },
    #[serde(rename_all = "camelCase")]
    Bars {
        /// Failed lookups needed for these counts.
        #[serde(skip_serializing_if = "super::is_zero")]
        failed: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        sample: Option<String>,
        total: Slice,
        bars: Vec<Slice>,
        not_counted: Slice,
        #[serde(skip_serializing_if = "Option::is_none")]
        unknown: Option<Slice>,
    },
}

/// Either final counts or a waiting state while lookups are in flight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum DiagramResult {
    Final(DiagramData),
    #[serde(rename_all = "camelCase")]
    Waiting {
        to_look_up: usize,
        so_far: DiagramData,
    },
}

#[derive(Debug)]
struct Body {
    kind: DiagramKind,
    filters: Vec<RowFilter>,
    trio: Option<Trio>,
    data: DiagramData,
}

#[derive(Debug)]
struct Diagram {
    within: String,
    who: Option<DiagramWho>,
    watch: Watch,
    body: Body,
}

fn hdr<'a>(c: &'a Contents, h: Option<&'a Header>) -> Option<&'a Header> {
    c.has_header.then_some(&c.header).or(h)
}

/// Active circle and chart counts beside the question on screen, one slot per kind.
#[derive(Debug, Default)]
pub(super) struct Diagrams([Option<Diagram>; 4]);

impl Diagrams {
    pub(super) fn whole_file_pairs(&self) -> Option<&Run> {
        let d = self.0.get(DiagramKind::Family as usize)?.as_ref()?;
        let filter = read_filter(&d.within).ok()?;
        (filter.names(&Column::two_hits) && !filter.names(&|c| !c.two_hits()))
            .then_some(&d.watch.run)
    }

    pub(super) fn pairs_pending(&self) -> bool {
        self.0.iter().flatten().any(|d| d.watch.run.pairs_pending())
    }

    native_only! {
        /// What was counted up to now, for the question that was asked last.
        pub(super) fn so_far(&self, kind: DiagramKind) -> Option<&DiagramData> {
            Some(&self.0.get(kind as usize)?.as_ref()?.body.data)
        }

        pub(super) fn is_behind(&self, contents: &Contents) -> bool {
            self.0.iter().flatten().any(|d| !d.watch.run.counted(contents))
        }

        pub(super) fn forget(&mut self, kind: DiagramKind) {
            if let Some(slot) = self.0.get_mut(kind as usize) {
                *slot = None;
            }
        }

        /// How many variants the one with the most of them still waits for.
        pub(super) fn most_to_look_up(&self) -> usize {
            self.0.iter().flatten().map(|d| d.watch.waiting()).max().unwrap_or(0)
        }

        pub(super) fn first_pending(&self) -> Option<usize> {
            self.0
                .iter()
                .flatten()
                .filter_map(|d| d.watch.run.first_pending())
                .min()
        }
    }

    pub(super) fn phase(&self) -> Option<usize> {
        self.0.iter().flatten().find_map(|d| d.watch.run.phase())
    }

    pub(super) fn to_look_up(&self) -> usize {
        self.0.iter().flatten().map(|d| d.watch.waiting()).sum()
    }

    pub(super) fn restart(&mut self, p: &Plans, c: &Contents, h: Option<&Header>) -> Res<()> {
        let Some(h) = hdr(c, h) else { return Ok(()) };
        for d in self.0.iter_mut().flatten() {
            *d = open(d.body.kind, std::mem::take(&mut d.within), d.who, p, h)?;
        }
        Ok(())
    }

    pub(super) fn go_on(&mut self, c: &Contents, r: &Replies, rows: usize) -> bool {
        self.0.iter_mut().flatten().any(|d| {
            d.watch
                .go_on(c, r, rows, |run, p| d.body.record(run, c, r, &p))
        })
    }

    pub(super) fn find_lookup(
        &mut self,
        c: &Contents,
        r: &Replies,
        n: usize,
    ) -> (Option<Wanted>, Vec<String>) {
        for d in self.0.iter_mut().flatten() {
            let found = d
                .watch
                .find_lookup(c, r, n, |run, p| d.body.record(run, c, r, &p));
            if !found.1.is_empty() {
                return found;
            }
        }
        (None, Vec::new())
    }

    pub(super) fn settle(&mut self, c: &Contents, r: &Replies, decided: &[Place]) {
        for d in self.0.iter_mut().flatten() {
            d.watch
                .settle(c, r, decided, |run, p| d.body.record(run, c, r, &p));
        }
    }

    #[expect(clippy::too_many_arguments, reason = "Internal session dispatch.")]
    pub(super) fn ask(
        &mut self,
        kind: DiagramKind,
        within: Option<String>,
        who: Option<DiagramWho>,
        p: &Plans,
        c: &Contents,
        h: Option<&Header>,
        ready: bool,
    ) -> Res<Option<DiagramResult>> {
        if !matches!(kind, DiagramKind::Shares | DiagramKind::Effects) && who.is_some() {
            return Err(Fault::new(
                "usage",
                "who is only for shareBars and effectBars.",
            ));
        }
        let within = within.unwrap_or_default().trim().to_owned();
        conditions(&within)?;
        let Some(slot) = self.0.get_mut(kind as usize) else {
            return Ok(None);
        };
        if slot
            .as_ref()
            .is_none_or(|d| d.within != within || d.who != who)
        {
            let Some(h) = hdr(c, h) else { return Ok(None) };
            *slot = Some(open(kind, within, who, p, h)?);
        }
        let Some(one) = slot.as_ref().filter(|d| ready && d.watch.run.counted(c)) else {
            return Ok(None);
        };
        let mut data = one.body.data.clone();
        let (DiagramData::Circles { failed, .. } | DiagramData::Bars { failed, .. }) = &mut data;
        *failed = one.watch.run.lookups().failed;
        Ok(Some(match one.watch.waiting() {
            0 => DiagramResult::Final(data),
            to_look_up => DiagramResult::Waiting {
                to_look_up,
                so_far: data,
            },
        }))
    }
}

type Res<T> = Result<T, Fault>;
type Items = Vec<(Option<&'static str>, String)>;
type Spec = (Option<String>, String, String, String, Items);

fn circle_spec(fam: bool) -> Spec {
    let (roles, parts, pre, probe) = if fam {
        (
            FAMILY_ROLES,
            FAMILY_PARTS,
            "child.",
            ASKS.first().map_or("", |q| q.0),
        )
    } else {
        (TUMOR_ROLES, TUMOR_PARTS, "tumor.", "")
    };
    let gt = |r: &Role, op| format!("{}.genotype {op}", r.name());
    let line = |m| {
        let each = roles
            .iter()
            .enumerate()
            .map(|(i, r)| gt(r, if m >> i & 1 == 1 { CARRIED } else { "= ref" }));
        each.collect::<Vec<_>>().join(" and ")
    };
    let none = line(0);
    let mut out: Items = parts
        .iter()
        .map(|&(m, id, _)| (Some(id), line(m)))
        .collect();
    let miss: Vec<_> = roles.iter().map(|r| gt(r, "= missing")).collect();
    out.push((None, format!("({})", miss.join(" or "))));
    out.push((None, none.clone()));
    if !fam {
        out.push((None, format!("{} and pass", line(1))));
    }
    let probe = if probe.is_empty() { none } else { probe.into() };
    (None, String::new(), pre.into(), probe, out)
}

fn bar_spec(fx: bool, who: Option<DiagramWho>, within: &str, p: &Plans, h: &Header) -> Res<Spec> {
    let (sample, car, pre) = focal(fx, who, within, p, h)?;
    let probe = if fx {
        and(&car, "consequence = missense")
    } else {
        car.clone()
    };
    let out = bar_items(fx, &pre);
    Ok((sample, car, pre, probe, out))
}

fn bar_items(fx: bool, pre: &str) -> Items {
    let mut out = Vec::with_capacity(8);
    if !fx {
        let (f, mut lo) = (format!("{pre}allele_fraction"), "");
        for (i, &(id, _)) in SHARE
            .1
            .iter()
            .take_while(|(k, _)| *k != MISSING)
            .enumerate()
        {
            let hi = SHARE_EDGES.get(i).copied();
            let s = match (lo, hi) {
                ("", Some(hi)) => format!("{f} < {hi}"),
                (lo, Some(hi)) => format!("{f} >= {lo} and {f} < {hi}"),
                (lo, None) => format!("{f} >= {lo}"),
            };
            out.push((Some(id), s));
            lo = hi.unwrap_or("");
        }
        out.push((None, format!("{f} = missing")));
    } else {
        let sp = format!("in ({})", SPLICE.join(", "));
        let mut shown = Vec::new();
        for &(id, _) in EFFECT.1.iter().take_while(|(k, _)| *k != OTHER) {
            let (op, rhs) = if id == "splice_site" {
                shown.extend(SPLICE);
                ("", sp.as_str())
            } else {
                shown.push(id);
                ("= ", id)
            };
            out.push((Some(id), format!("consequence {op}{rhs}")));
        }
        shown.push(UNKNOWN);
        out.push((
            Some(OTHER),
            format!(
                "consequence != {MISSING} and not consequence in ({})",
                shown.join(", ")
            ),
        ));
        out.push((None, format!("consequence = {MISSING}")));
        out.push((None, format!("consequence = {UNKNOWN}")));
    }
    out
}

/// The same predicates as the counts, before adding any surrounding question.
pub(super) fn parts(family: bool) -> Vec<(String, String)> {
    let mut extra = [UNSETTLED, NONE].into_iter();
    let mut parts: Vec<_> = circle_spec(family)
        .4
        .into_iter()
        .filter_map(|(id, line)| Some((id.or_else(|| extra.next())?.to_owned(), line)))
        .collect();
    if family {
        for q in make_questions("", false, DiagramKind::Family) {
            for (suffix, line) in [
                ("", q.well_read_filter),
                ("-badly", q.not_well_read_filter),
                ("-unread", q.without_a_reading_filter),
                ("-unknown", q.unknown_filter),
            ] {
                parts.push((format!("{}{suffix}", q.id), line));
            }
        }
    }
    parts
}

pub(super) fn carried(pre: &str) -> String {
    format!("{pre}genotype {CARRIED}")
}

pub(super) fn bar(pre: &str, effect: bool, id: &str) -> Option<String> {
    let mut extra = [MISSING, UNKNOWN].into_iter();
    bar_items(effect, pre)
        .into_iter()
        .find(|(key, _)| key.or_else(|| extra.next()) == Some(id))
        .map(|(_, line)| line)
}

// A bar follows the child or tumor. Without either role the sample
// chosen by the reader (including the only sample) owns plain fields.
pub(super) fn focus(has: impl Fn(Role) -> bool, pair: bool) -> Option<Role> {
    match (has(Role::Child), has(Role::Tumor)) {
        (true, true) if pair => Some(Role::Tumor),
        (true, _) => Some(Role::Child),
        (_, true) => Some(Role::Tumor),
        _ => None,
    }
}

pub(super) fn prefix(role: Option<Role>) -> String {
    role.map_or_else(String::new, |r| format!("{}.", r.name()))
}

// Choosing the default sample keeps each chart's own subject, including
// the tumor chart in a family file. A sample without a role stays plain:
// the table and the copied command already select it by name.
pub(super) fn reading_prefix(people: &Roles, sample: Option<&str>, default: String) -> String {
    let Some(name) = sample else { return default };
    if people.child.as_deref().or(people.tumor.as_deref()) == Some(name) {
        return default;
    }
    prefix(
        Role::ALL
            .into_iter()
            .find(|&role| people.get(role) == Some(name)),
    )
}

pub(super) fn qualify(line: &str, pre: &str) -> Res<String> {
    if pre.is_empty() || line.trim().is_empty() {
        return Ok(line.into());
    }
    Ok(read_filter(line)?.qualify(line, pre, &Column::is_sample))
}

fn focal(
    fx: bool,
    who: Option<DiagramWho>,
    within: &str,
    p: &Plans,
    h: &Header,
) -> Res<(Option<String>, String, String)> {
    let people = p.people(h)?;
    let picked = if let Some(w) = who {
        let role = if w == DiagramWho::Child {
            Role::Child
        } else {
            Role::Tumor
        };
        let err = |why| {
            cast_fault(
                h,
                None,
                CastFault::Role {
                    message: people.how_to_fill(role, &why),
                    role,
                    why,
                },
            )
        };
        Some(people.need(role).map_err(err)?)
    } else {
        let field = if fx { "genotype" } else { "allele_fraction" };
        if people.get(Role::Child).is_some() && people.get(Role::Tumor).is_some() {
            let why = PeopleFault::ChildOrTumor {
                field: field.to_owned(),
            };
            return Err(cast_fault(h, None, CastFault::People(why)));
        }
        focus(|role| people.get(role).is_some(), false).and_then(|role| people.get(role))
    };
    if let Some(k) = picked {
        let pre = prefix(Some(k.role));
        return Ok((h.samples().get(k.place).cloned(), carried(&pre), pre));
    }
    let car = carried("");
    let cast = p.counting(&car, within)?.crew(h)?.cast;
    let name = cast
        .samples()
        .first()
        .and_then(|&i| h.samples().get(i))
        .cloned();
    Ok((
        name.clone(),
        if name.is_some() {
            car
        } else {
            "alt != missing".into()
        },
        String::new(),
    ))
}

fn open(
    kind: DiagramKind,
    within: String,
    who: Option<DiagramWho>,
    p: &Plans,
    h: &Header,
) -> Res<Diagram> {
    let is_bars = matches!(kind, DiagramKind::Shares | DiagramKind::Effects);
    let fx = kind == DiagramKind::Effects;
    let (sample, car, pre, probe_own, items) = if is_bars {
        bar_spec(fx, who, &within, p, h)?
    } else {
        circle_spec(kind == DiagramKind::Family)
    };
    let head = if pre.is_empty() { "" } else { ANY_GT };
    let w = if within.is_empty() {
        String::new()
    } else {
        let pre = reading_prefix(&p.people(h)?.roles(), p.sample.as_deref(), pre);
        format!("({})", qualify(&within, &pre)?)
    };
    let base = and(&and(head, &w), &car);
    let probe = p.counting(&probe_own, &base)?;
    let cast = probe.crew(h)?.cast;
    let mut plan = probe.plan(h, &cast)?;
    let samples = cast.samples();
    let f = if base.is_empty() {
        Filter::everything()
    } else {
        cast.filter(read_filter(&base)?)
    };
    let mut pairs = false;
    if let Some(rows) = &mut plan.selection {
        let mut rf = RowFilter::new(f, samples.to_vec()).with_names(p.has_names());
        if fx {
            rf = rf.beside(Column::Consequence);
        }
        pairs = rf.pairs.is_some();
        // Keep unresolved alleles just for this question's unknown counts.
        rows.keep_unknown = kind == DiagramKind::Family && pairs;
        rows.filter = rf;
    }
    plan.family = None;
    plan.shares.clear();
    let (mut filters, mut built) = (Vec::new(), Vec::new());
    for (id, own) in items {
        let filter = and(&base, &own);
        let parsed = cast.filter(read_filter(if fx { &filter } else { &own })?);
        let s = if fx { samples.to_vec() } else { Vec::new() };
        filters.push(RowFilter::new(parsed, s).with_names(p.has_names()));
        built.push(slice(id, breakdown(pairs, filter)));
    }
    let trio = cast.trio();
    let data = build_data(kind, sample, base, trio, built, pairs);
    Ok(Diagram {
        within,
        who,
        watch: Watch::new(plan),
        body: Body {
            kind,
            filters,
            trio,
            data,
        },
    })
}

fn build_data(
    kind: DiagramKind,
    sample: Option<String>,
    base: String,
    trio: Option<Trio>,
    mut built: Vec<Slice>,
    pairs: bool,
) -> DiagramData {
    if matches!(kind, DiagramKind::Shares | DiagramKind::Effects) {
        let unknown = (kind == DiagramKind::Effects).then(|| built.pop().unwrap_or_default());
        let not_counted = built.pop().unwrap_or_default();
        let total = slice(None, base);
        DiagramData::Bars {
            failed: 0,
            sample,
            total,
            bars: built,
            not_counted,
            unknown,
        }
    } else {
        let passed_tumor_only =
            (kind == DiagramKind::TumorNormal).then(|| built.pop().unwrap_or_default());
        let none = built.pop().unwrap_or_default();
        let unsettled = built.pop().unwrap_or_default();
        let questions = trio.map(|_| make_questions(&base, pairs, kind));
        DiagramData::Circles {
            failed: 0,
            whole: slice(None, base),
            parts: built,
            unsettled,
            none,
            questions,
            two_hits_omitted: (kind == DiagramKind::Family && !pairs).then_some(super::NEED_GENES),
            passed_tumor_only,
        }
    }
}

// A part describes one allele. Adding its condition to two_hits would retest both.
fn breakdown(pairs: bool, filter: String) -> String {
    if pairs { String::new() } else { filter }
}

fn make_questions(base: &str, pairs: bool, kind: DiagramKind) -> Vec<QuestionCounts> {
    let f = |s: &str| breakdown(pairs, and(base, s));
    ASKS.into_iter()
        .filter(|(_, word, _)| {
            *word != FamilyWord::TwoHits || (kind == DiagramKind::Family && pairs)
        })
        .map(|(id, _, _)| QuestionCounts {
            id,
            filter: f(id),
            well_read_filter: f(&format!("{id} and well_read")),
            not_well_read_filter: f(&format!("{id} and not well_read")),
            without_a_reading_filter: f(&format!("{id} and well_read = missing")),
            unknown_filter: f(&format!("{id} = missing")),
            ..QuestionCounts::default()
        })
        .collect()
}

impl Body {
    fn record(&mut self, run: &Run, c: &Contents, r: &Replies, place: &RowPlace) {
        let (scope, is_fx) = (run.plan.read(), self.kind == DiagramKind::Effects);
        for i in place.alleles.clone().filter(|&i| run.has((place.block, i))) {
            let at = (place.block, i);
            let Some(allele) = c.columns.allele(at.0, at.1) else {
                continue;
            };
            let out = if is_fx && let Some(Lookup::Send(name)) = run.lookup(c, at) {
                r.get(&scope, &name)
            } else {
                None
            };
            let reply = out.as_ref().and_then(|o| o.reply());
            match &mut self.data {
                DiagramData::Circles {
                    whole,
                    parts,
                    unsettled,
                    none,
                    questions,
                    passed_tumor_only,
                    ..
                } => {
                    let pair = run
                        .plan
                        .selection
                        .as_ref()
                        .filter(|rows| rows.keep_unknown)
                        .and_then(|_| run.answer(at));
                    let unknown = pair == Some(Answer::Unknown);
                    let (n, mut id) = (parts.len(), NONE);
                    let all = parts.iter_mut().chain([unsettled, none]);
                    for (j, (rf, slot)) in self.filters.iter().zip(all).enumerate() {
                        if rf.decide_allele(&&allele, None) == Answer::Yes {
                            if !unknown {
                                slot.count += 1;
                            }
                            id = slot.id.unwrap_or(if j == n { UNSETTLED } else { NONE });
                            break;
                        }
                    }
                    if let Some((trio, qs)) = self.trio.zip(questions.as_mut()) {
                        record_questions(trio, qs, id, &allele, pair);
                    }
                    if unknown {
                        continue;
                    }
                    whole.count += 1;
                    if let Some((rf, pto)) = self.filters.last().zip(passed_tumor_only.as_mut())
                        && rf.decide_allele(&&allele, None) == Answer::Yes
                    {
                        pto.count += 1;
                    }
                }
                DiagramData::Bars {
                    total,
                    bars,
                    not_counted,
                    unknown,
                    ..
                } => {
                    total.count += 1;
                    let all = bars.iter_mut().chain([not_counted]).chain(unknown.as_mut());
                    for (rf, slot) in self.filters.iter().zip(all) {
                        if rf.decide_allele(&&allele, reply) == Answer::Yes {
                            slot.count += 1;
                            if !is_fx {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn record_questions(
    trio: Trio,
    qs: &mut [QuestionCounts],
    id: &'static str,
    allele: &Kept<'_>,
    pair: Option<Answer>,
) {
    let bump = |m: &mut BTreeMap<_, usize>, k: &mut usize| {
        *k += 1;
        *m.entry(id).or_default() += 1;
    };
    for (q, (_, word, _)) in qs.iter_mut().zip(ASKS) {
        let answer = match (word, pair) {
            (FamilyWord::TwoHits, Some(answer)) => answer,
            (_, Some(Answer::Unknown)) => continue,
            _ => trio.answer(word, &allele),
        };
        match answer {
            Answer::Yes => {
                bump(&mut q.by_part, &mut q.count);
                match trio.value(FamilyWord::WellRead, &allele) {
                    Value::Flag(true) => bump(&mut q.well_read_by_part, &mut q.well_read),
                    Value::Flag(false) => q.not_well_read += 1,
                    _ => q.without_a_reading += 1,
                }
            }
            Answer::Unknown => bump(&mut q.unknown_by_part, &mut q.unknown),
            _ => {}
        }
    }
}

fn and(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_owned(),
        (_, true) => a.to_owned(),
        (false, false) => format!("{a} and {b}"),
    }
}

impl super::Session {
    /// The diagrams available for the roles that the engine resolved from this file.
    pub fn diagrams(&self) -> Vec<(DiagramKind, Option<DiagramWho>)> {
        let mut kinds = Vec::new();
        let has = |role| self.crew.people.iter().any(|p| p.person.role == role);
        if FAMILY_ROLES.iter().copied().all(has) {
            kinds.push((DiagramKind::Family, None));
        }
        if TUMOR_ROLES.iter().copied().all(has) {
            kinds.push((DiagramKind::TumorNormal, None));
        }
        for kind in [DiagramKind::Shares, DiagramKind::Effects] {
            if has(Role::Child) && has(Role::Tumor) {
                kinds.push((kind, Some(DiagramWho::Child)));
                kinds.push((kind, Some(DiagramWho::Tumor)));
            } else {
                kinds.push((kind, None));
            }
        }
        kinds
    }
}
