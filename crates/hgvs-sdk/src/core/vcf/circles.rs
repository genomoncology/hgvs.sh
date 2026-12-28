//! What a viewer lets a person choose beside the table: the parts of the circles, the questions about
//! a family and the bars of two charts. Each has its name and its count, and says whether it can be
//! chosen.

use super::Role;
use super::present::{
    ASKS, DOUBTS, EFFECT, FAMILY_PARTS, Names, NONE, OF_FAMILY, OF_TUMOR, SHARE, TUMOR_PARTS, UNSETTLED, part_name,
};
use super::session::{DiagramData, QuestionCounts};

/// The question that needs both changes in the table.
pub(crate) const TWO_HITS: &str = "two_hits";
/// Only somebody with one X has it from his mother alone.
const FOR_A_BOY: &str = "x_from_mother";
/// Why nothing else can be chosen beside two hits.
const BOTH_STAY: &str =
    "Both hits have to stay in the table, so nothing else can be chosen now.";

/// A part, a question or a bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// What [`VcfView::pick`](crate::VcfView::pick) takes.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What a question means, in a few words.
    pub about: Option<&'static str>,
    /// How many variants it has. None until somebody counted them.
    pub count: Option<usize>,
    /// Whether the table shows only these.
    pub is_chosen: bool,
    /// Whether it leads anywhere.
    pub can_be_chosen: bool,
    /// Who carries these variants, for a part of the circles.
    pub carriers: Vec<Role>,
    /// What no circle and no bar can show, or an answer to the question before it that isn't certain.
    pub is_aside: bool,
}

/// Who carries what: a circle for each person, and what one can choose in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Circles {
    /// Whose circles these are: the child, the father and the mother, or the tumor and the normal
    /// sample.
    pub rings: &'static [Role],
    /// What all of them together are called, as in "Whole family".
    pub home: &'static str,
    /// The parts, and then what nobody can settle and what none of them carries.
    pub parts: Vec<Pick>,
    /// What one can ask about a family. The answers that aren't certain stand behind their question.
    pub questions: Vec<Pick>,
    /// Whether more can still come.
    pub is_so_far: bool,
    /// Why nothing can be chosen.
    pub refusal: Option<&'static str>,
}

/// A small chart of what the child or the tumor carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bars {
    /// What stands above it.
    pub title: &'static str,
    /// The bars, and then what has none.
    pub bars: Vec<Pick>,
    /// Whether more can still come.
    pub is_so_far: bool,
    /// Whether it stays empty until variants are looked up.
    pub needs_look_ups: bool,
    /// Why nothing can be chosen.
    pub refusal: Option<&'static str>,
}

pub(crate) const FAMILY: &[Role] = &[Role::Child, Role::Father, Role::Mother];
pub(crate) const TUMOR: &[Role] = &[Role::Tumor, Role::Normal];

/// What the table shows, as far as it matters for the drawing.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Now<'a> {
    /// The name of the part or question, or the ID of the bar, that is chosen.
    pub(crate) chosen: Option<&'a str>,
    /// The filter asks for two hits.
    pub(crate) has_pairs: bool,
    /// The child is a girl.
    pub(crate) is_girl: bool,
    /// More can still come.
    pub(crate) is_so_far: bool,
}

impl Now<'_> {
    fn refusal(&self) -> Option<&'static str> {
        self.has_pairs.then_some(BOTH_STAY)
    }
}

/// What a part or a question is called.
pub(crate) fn name_of(id: &str) -> String {
    part_name(id).unwrap_or_default()
}

impl Circles {
    pub(crate) fn new(rings: &'static [Role], data: Option<&DiagramData>, now: Now<'_>) -> Self {
        let (parts, asked) = match data {
            Some(DiagramData::Circles {
                parts,
                unsettled,
                none,
                questions,
                ..
            }) => {
                let parts = parts.iter().filter_map(|one| Some((one.id?, one.count)));
                let aside = [(UNSETTLED, unsettled.count), (NONE, none.count)];
                (parts.chain(aside).collect(), questions.as_deref())
            }
            _ => (Vec::new(), None),
        };
        let pick = |id: &str, mask: u8| {
            let count = parts.iter().find(|(known, _)| *known == id);
            let count = count.map(|(_, count)| *count);
            let is_chosen = now.chosen == Some(&*name_of(id));
            let carriers = rings.iter().enumerate();
            Pick {
                id: id.to_owned(),
                name: name_of(id),
                about: None,
                count,
                is_chosen,
                can_be_chosen: !now.has_pairs && (is_chosen || count != Some(0)),
                carriers: carriers
                    .filter(|(at, _)| mask >> at & 1 == 1)
                    .map(|(_, role)| *role)
                    .collect(),
                is_aside: mask == 0,
            }
        };
        let is_family = rings.contains(&Role::Child);
        let shapes = if is_family { FAMILY_PARTS } else { TUMOR_PARTS };
        let shapes = shapes.iter().map(|(mask, id, _)| pick(id, *mask));
        let aside = [UNSETTLED, NONE].map(|id| pick(id, 0));
        let questions = ASKS.iter().filter(|_| is_family);
        let questions = questions.filter(|(id, ..)| *id != FOR_A_BOY || !now.is_girl);
        Self {
            rings,
            home: if is_family { OF_FAMILY[1] } else { OF_TUMOR[1] },
            parts: shapes.chain(aside).collect(),
            questions: questions
                .flat_map(|(id, _, [_, about])| {
                    let mut asked = asked.unwrap_or_default().iter();
                    question(id, about, asked.find(|one| one.id == *id), now)
                })
                .collect(),
            is_so_far: now.is_so_far,
            refusal: now.refusal(),
        }
    }
}

/// A question, and then its answers that aren't certain, if there are any.
fn question(
    id: &str,
    about: &'static str,
    asked: Option<&QuestionCounts>,
    now: Now<'_>,
) -> Vec<Pick> {
    let is_pair = id == TWO_HITS;
    let doubts = asked.map_or([0; 3], |one| {
        [one.not_well_read, one.without_a_reading, one.unknown]
    });
    let chosen = |id: &str| now.chosen == Some(&*name_of(id));
    let of_doubt = |key: &str| format!("{id}-{key}");
    let is_open = |doubt: Option<&str>| match doubt {
        // Its filter takes all of them, however well they were read.
        None if is_pair => true,
        _ => !now.has_pairs,
    };
    let has_any = asked.is_none_or(|one| one.well_read + doubts.iter().sum::<usize>() > 0);
    let is_under = DOUBTS.iter().any(|(key, _)| chosen(&of_doubt(key)));
    let mut picks = vec![Pick {
        id: id.to_owned(),
        name: name_of(id),
        about: Some(about),
        count: asked.map(|one| if is_pair { one.count } else { one.well_read }),
        is_chosen: chosen(id) || is_pair && now.has_pairs,
        can_be_chosen: is_open(None) && (has_any || is_pair || is_under || chosen(id)),
        carriers: Vec::new(),
        is_aside: false,
    }];
    for ((key, name), count) in DOUBTS.iter().zip(doubts) {
        let id = of_doubt(key);
        let is_chosen = chosen(&id);
        if count == 0 && !is_chosen {
            continue;
        }
        picks.push(Pick {
            is_chosen,
            name: match (is_pair, *key) {
                (true, "badly" | "unread") => format!("of these, {name}"),
                _ => (*name).to_owned(),
            },
            id,
            about: None,
            count: Some(count),
            can_be_chosen: is_open(Some(key)),
            carriers: Vec::new(),
            is_aside: true,
        });
    }
    picks
}

impl Bars {
    pub(crate) fn new(is_effect: bool, data: Option<&DiagramData>, now: Now<'_>) -> Self {
        let (title, names): (_, Names) = if is_effect { EFFECT } else { SHARE };
        let mut counts = Vec::new();
        if let Some(DiagramData::Bars {
            bars,
            not_counted,
            unknown,
            ..
        }) = data
        {
            // They stand in the order of the names.
            let all = bars.iter().chain([not_counted]).chain(unknown);
            counts.extend(all.map(|one| (one.id, one.count)));
        }
        let bar = |(at, (id, name)): (usize, &(&str, &'static str))| {
            let (known, count) = counts.get(at).copied().unzip();
            let is_chosen = now.chosen == Some(*id);
            Pick {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                about: None,
                count,
                is_chosen,
                can_be_chosen: !now.has_pairs && (is_chosen || count != Some(0)),
                carriers: Vec::new(),
                is_aside: known.map_or(["missing", "unknown"].contains(id), |id| id.is_none()),
            }
        };
        Self {
            title,
            bars: names.iter().enumerate().map(bar).collect(),
            is_so_far: now.is_so_far,
            needs_look_ups: false,
            refusal: now.refusal(),
        }
    }
}
