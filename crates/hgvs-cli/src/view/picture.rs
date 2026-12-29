//! What stands over the table of a family or a tumor: circles that say who carries what, questions
//! and two small charts. Every line of the lists can be chosen, and the table then shows only that.

use super::app::{Cursor, File, Move, Place};
use super::draw::{BOLD, DOUBT, MARKED, PLAIN, Page, QUIET, Room, count, cut, width};
use hgvs_sh::{
    VcfView,
    vcf::{Bars, Circles, Pick, Role},
};
use ratatui::{
    crossterm::event::KeyCode,
    style::{Color, Modifier, Style},
};
use std::ops::Range;

/// The question that has to be typed, because it needs look-ups.
const TWO_HITS: &str = "two_hits";
/// What is written over a line of a circle has none of its color.
const OVER: Style = PLAIN.fg(Color::Reset);
const SO_FAR: &str = "so far";
/// A list that is wider than this keeps its numbers too far from their names.
const WIDEST: usize = 44;

/// One of the lists beside the circles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shelf {
    Family,
    Questions,
    Tumor,
    Charts,
}

#[derive(Debug, Default)]
pub(super) struct Picture {
    is_hidden: bool,
    shelf: Option<Shelf>,
    /// The marked line, while the keys go here and not to the table.
    pub(super) mark: Option<Cursor>,
    pub(super) circles: Option<Circles>,
    bars: Option<[Bars; 2]>,
    /// The list as it was drawn last. A digit means one of these, whatever came in since.
    drawn: Vec<Choice>,
    /// Where somebody was before the first choice.
    home: Option<Home>,
    /// A key put the two hits into the filter, and nobody typed them.
    has_two_hits: bool,
    /// The choice that waits for a yes to look-ups.
    wants: Option<Choice>,
}

/// Where the way back leads.
#[derive(Debug)]
struct Home {
    place: Place,
    /// What was typed and sorted by after the choice, and whether only notes were listed. If that is something else now, the place from
    /// before is no longer the same table.
    words: Words,
}

type Words = (String, Option<(usize, bool)>, bool);

fn words(view: &VcfView) -> Words {
    (view.typed().to_owned(), view.sorted(), view.only_notes())
}

/// Something to choose, by its name. Its line can be another one a moment later.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Choice {
    list: List,
    id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Circles,
    Shares,
    Effects,
}

fn shelves(view: &VcfView) -> Vec<Shelf> {
    let mut all = Vec::new();
    for rings in view.rings() {
        if rings.contains(&Role::Child) {
            all.extend([Shelf::Family, Shelf::Questions]);
        } else {
            all.push(Shelf::Tumor);
        }
    }
    if !all.is_empty() {
        all.push(Shelf::Charts);
    }
    all
}

/// So many lines it takes if there is room for the table too.
fn lines(room: Room) -> Option<usize> {
    let more = room.height.checked_sub(24)?;
    (room.width >= 80).then_some(9 + (more / 3).min(5))
}

impl Picture {
    /// How many lines of the screen it takes. In a small window it takes all of them, and only while
    /// the keys go to it.
    pub(super) fn height(&self, view: &VcfView, room: Room) -> usize {
        if view.rings().is_empty() {
            return 0;
        }
        match lines(room) {
            Some(lines) if !self.is_hidden || self.mark.is_some() => lines,
            None if self.mark.is_some() => room.height.saturating_sub(5),
            _ => 0,
        }
    }

    /// Whether no line is left for the table.
    pub(super) fn is_alone(&self, room: Room) -> bool {
        self.mark.is_some() && lines(room).is_none()
    }

    /// Nothing is counted or looked up for what nobody sees.
    pub(super) fn hide_unseen(&self, view: &mut VcfView, room: Room, is_open: bool) {
        let is_seen = is_open && self.height(view, room) > 0;
        if !is_seen {
            view.hide_circles();
        }
        if !is_seen || self.shelf != Some(Shelf::Charts) {
            view.hide_bars();
        }
    }

    /// Get what is drawn. The mark stays on what it is on, though its line may be another one now.
    pub(super) fn fetch(&mut self, view: &mut VcfView, room: Room) {
        if self.height(view, room) == 0 {
            (self.circles, self.bars) = (None, None);
            return;
        }
        let marked = self
            .mark
            .and_then(|at| self.choices().get(at.mark).cloned());
        self.circles = view.circles();
        if self.shelf.is_none() {
            let rings = self.circles.as_ref().map_or(&[][..], |one| one.rings);
            self.shelf = Some(match rings.contains(&Role::Tumor) {
                true => Shelf::Tumor,
                false => Shelf::Family,
            });
        }
        self.bars = (self.shelf == Some(Shelf::Charts)).then(|| view.bars());
        let choices = self.choices();
        if let Some(cursor) = &mut self.mark {
            let at = choices.iter().position(|one| Some(one) == marked.as_ref());
            cursor.mark = at.unwrap_or(cursor.mark);
            cursor.fit(choices.len(), choices.len());
        }
    }

    /// Every line of the list on the screen. Effects that nobody looked up have none.
    fn lines(&self) -> Vec<(List, &Pick)> {
        let circles = self.circles.iter();
        let (list, picks): (_, Vec<_>) = match self.shelf {
            Some(Shelf::Family | Shelf::Tumor) => {
                (List::Circles, circles.flat_map(|one| &one.parts).collect())
            }
            Some(Shelf::Questions) => {
                let asked = circles.flat_map(|one| &one.questions);
                (List::Circles, asked.collect())
            }
            Some(Shelf::Charts) => {
                let bars = self
                    .bars
                    .iter()
                    .flatten()
                    .zip([List::Shares, List::Effects]);
                let bars = bars.filter(|(one, _)| !one.needs_look_ups);
                return bars
                    .flat_map(|(one, list)| one.bars.iter().map(move |pick| (list, pick)))
                    .collect();
            }
            None => return Vec::new(),
        };
        picks.into_iter().map(|pick| (list, pick)).collect()
    }

    fn picks(&self) -> Vec<&Pick> {
        self.lines().into_iter().map(|(_, pick)| pick).collect()
    }

    fn choices(&self) -> Vec<Choice> {
        let choice = |(list, pick): (List, &Pick)| Choice {
            list,
            id: pick.id.clone(),
        };
        self.lines().into_iter().map(choice).collect()
    }

    /// This is what a person sees now.
    pub(super) fn note(&mut self) {
        self.drawn = self.choices();
    }

    /// Give the keys to the list, with the chosen line marked.
    fn enter(&mut self) {
        let mark = self.picks().iter().position(|pick| pick.is_chosen);
        self.mark = Some(Cursor {
            mark: mark.unwrap_or(0),
            top: 0,
        });
        self.note();
    }

    fn turn(&mut self, view: &mut VcfView, to_right: bool) -> Result<(), String> {
        let shelves = shelves(view);
        let at = shelves.iter().position(|one| Some(*one) == self.shelf);
        let (at, all) = (at.unwrap_or(0), shelves.len().max(1));
        let next = if to_right { at + 1 } else { at + all - 1 };
        self.shelf = shelves.get(next % all).copied();
        let is_shown = |rings: &&&[Role]| match self.shelf {
            Some(Shelf::Tumor) => rings.contains(&Role::Tumor),
            Some(Shelf::Family | Shelf::Questions) => rings.contains(&Role::Child),
            _ => false,
        };
        let rings = view.rings();
        let shown = rings.iter().find(is_shown);
        let shown = shown.map_or(Ok(()), |rings| view.show_rings(rings));
        self.mark = Some(Cursor::default());
        shown.map_err(|error| error.to_string())
    }
}

/* ---------- Keys ---------- */

/// What a key led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Led {
    /// The key means nothing here.
    Nowhere,
    Here,
    /// The question needs look-ups, and nobody said yes to them.
    Asks,
}

/// A key over a table with circles, before the table has it.
pub(super) fn press(
    file: &mut File,
    code: KeyCode,
    room: Room,
    notice: &mut Option<String>,
) -> Led {
    if file.view.about().is_none() {
        return Led::Nowhere;
    }
    if let KeyCode::Char('v') | KeyCode::Tab = code
        && file.view.rings().is_empty()
    {
        *notice = Some(why_none(&file.view));
        return Led::Here;
    }
    match code {
        KeyCode::Char('v') if lines(room).is_some() => {
            file.picture.is_hidden = file.picture.mark.is_some() || !file.picture.is_hidden;
            file.picture.mark = None;
            return Led::Here;
        }
        KeyCode::Char('v') if file.picture.mark.is_some() => {
            file.picture.mark = None;
            return Led::Here;
        }
        KeyCode::Char('v') | KeyCode::Tab if file.picture.mark.is_none() => {
            file.picture.mark = Some(Cursor::default());
            file.picture.fetch(&mut file.view, room);
            file.picture.enter();
            return Led::Here;
        }
        KeyCode::Char(digit @ '1'..='9') if !file.view.rings().is_empty() => {
            let at = digit.to_digit(10).unwrap_or(1) as usize - 1;
            // The bars of the charts have no numbers.
            let choice = file.picture.drawn.get(at).cloned();
            let choice = choice.filter(|_| file.picture.shelf != Some(Shelf::Charts));
            let Some(choice) = choice else {
                let text = "No part with this number is on the screen. Tab leads to the parts.";
                *notice = Some(text.to_owned());
                return Led::Here;
            };
            return choose(file, choice, notice);
        }
        KeyCode::Esc if file.picture.mark.is_none() && is_picked(file) => {
            leave(file, notice);
            return Led::Here;
        }
        _ => {}
    }
    let Some(cursor) = &mut file.picture.mark else {
        return Led::Nowhere;
    };
    if let Some(way) = Move::of(code, false) {
        cursor.go(way, 8);
        return Led::Here;
    }
    let at = cursor.mark;
    match code {
        KeyCode::Tab | KeyCode::Right | KeyCode::Left => {
            let is_forward = code != KeyCode::Left;
            let before = file.view.filter().to_owned();
            if let Err(fault) = file.picture.turn(&mut file.view, is_forward) {
                *notice = Some(fault);
            }
            if file.view.filter() != before {
                file.restart();
            }
            file.picture.fetch(&mut file.view, room);
            file.picture.enter();
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            if let Some(choice) = file.picture.choices().get(at).cloned() {
                return choose(file, choice, notice);
            }
        }
        KeyCode::Esc => file.picture.mark = None,
        _ => {
            file.picture.mark = None;
            return Led::Nowhere;
        }
    }
    Led::Here
}

/// Why a file has no circles, and what would help.
fn why_none(view: &VcfView) -> String {
    match view.about().map_or(0, |about| about.people.len()) {
        0 => "Nobody’s genotypes are in this file, so there are no circles.",
        1 => "One person is in this file. Circles need a family, or a tumor and its normal.",
        _ => "Circles need child, father and mother, or tumor and normal. w names them.",
    }
    .to_owned()
}

/// Whether the table shows only what was chosen here.
pub(super) fn is_picked(file: &File) -> bool {
    let has_two_hits = file.picture.has_two_hits && file.view.has_two_hits();
    file.view.picks().next().is_some() || has_two_hits
}

/// Show only this, or everybody again if that is so already.
fn choose(file: &mut File, choice: Choice, notice: &mut Option<String>) -> Led {
    let lines = file.picture.lines();
    let mut lines = lines.iter();
    let line = lines.find(|(list, pick)| (*list, &pick.id) == (choice.list, &choice.id));
    if line.is_some_and(|(_, pick)| !pick.can_be_chosen) {
        let refusal = file.picture.circles.as_ref().and_then(|one| one.refusal);
        let nothing = "There is no such variant.".to_owned();
        *notice = Some(refusal.map_or(nothing, str::to_owned));
        return Led::Here;
    }
    if choice.id == TWO_HITS && file.view.look_ups().address.is_none() {
        file.picture.wants = Some(choice);
        return Led::Asks;
    }
    take(file, &choice, notice);
    Led::Here
}

/// Put the choice in force. The keys go to the table then.
fn take(file: &mut File, choice: &Choice, notice: &mut Option<String>) {
    let (place, was_picked) = (file.place(), is_picked(file));
    let before = words(&file.view);
    let picked = match choice.list {
        List::Circles => file.view.pick(&choice.id),
        List::Shares => file.view.pick_bar(false, &choice.id),
        List::Effects => file.view.pick_bar(true, &choice.id),
    };
    if let Err(error) = picked {
        *notice = Some(error.to_string());
        return;
    }
    let is_two_hits = choice.id == TWO_HITS;
    let picture = &mut file.picture;
    picture.has_two_hits = is_two_hits || picture.has_two_hits;
    picture.mark = None;
    let is_back = was_picked && !is_picked(file);
    let home = match file.picture.home.take() {
        _ if !was_picked => Some(place),
        // Nothing else was asked since, so the first place is still the way back.
        Some(home) if home.words == before => Some(home.place),
        _ => None,
    };
    match home {
        Some(home) if is_back => return file.go_back(&home),
        Some(place) => {
            let words = words(&file.view);
            file.picture.home = Some(Home { place, words });
        }
        None => {}
    }
    file.restart();
}

/// Somebody answered the question about look-ups. After a yes, go on with the choice that asked it.
pub(super) fn go_on(file: &mut File, is_on: bool, notice: &mut Option<String>) {
    if let Some(choice) = file.picture.wants.take()
        && is_on
    {
        take(file, &choice, notice);
    }
}

/// Show everybody again, where somebody was before.
fn leave(file: &mut File, notice: &mut Option<String>) {
    file.picture.mark = None;
    let now = words(&file.view);
    let home = file.picture.home.take();
    if let Some(home) = home.filter(|home| home.words == now) {
        return file.go_back(&home.place);
    }
    // Something else was typed or sorted since, and that stays.
    let has_picks = file.view.picks().next().is_some();
    let left = if has_picks {
        file.view.show_everybody()
    } else {
        file.view.pick(TWO_HITS)
    };
    match left {
        Ok(()) => file.restart(),
        Err(error) => *notice = Some(error.to_string()),
    }
}

/* ---------- The drawing ---------- */

/// The one color of a person, in the circles and in the lists.
fn color(role: Role) -> Color {
    match role {
        Role::Child => Color::Yellow,
        Role::Father | Role::Normal => Color::Cyan,
        Role::Mother | Role::Tumor => Color::Magenta,
    }
}

const fn title(role: Role) -> &'static str {
    match role {
        Role::Child => "Child",
        Role::Father => "Father",
        Role::Mother => "Mother",
        Role::Tumor => "Tumor",
        Role::Normal => "Normal",
    }
}

/// Where the circles stand, in dots. A sign has two dots beside each other and four over each other.
struct Shape {
    across: i64,
    down: i64,
    /// Half the width and half the height of each circle.
    half: (i64, i64),
    middles: Vec<(i64, i64)>,
}

impl Shape {
    /// The circles are a little wider than high, so that a number fits in each part.
    fn new(rings: usize, lines: usize) -> Self {
        let down = i64::try_from(lines).unwrap_or(9) * 4;
        // In thousandths: how high all are, and how far apart their middles are.
        let (high, apart) = if rings == 3 { (3003, 579) } else { (2000, 614) };
        let half_height = down * 1000 / high;
        let wide = if rings == 3 {
            half_height * 6
        } else {
            half_height * 5
        };
        let half = (wide / 4, half_height);
        let side = half.0 * apart / 1000;
        let left = half.0;
        let low = down - half_height;
        let middles = if rings == 3 {
            vec![
                (left + side, half_height),
                (left, low),
                (left + 2 * side, low),
            ]
        } else {
            vec![(left, low), (left + 2 * side, low)]
        };
        Self {
            across: 2 * (half.0 + side),
            down,
            half,
            middles,
        }
    }

    fn signs(&self) -> usize {
        usize::try_from(self.across / 2 + 1).unwrap_or(0)
    }

    /// Which circles have this dot, as one bit for each.
    fn rings_at(&self, x: i64, y: i64) -> usize {
        let (wide, high) = self.half;
        let is_in = |(middle_x, middle_y): &(i64, i64)| {
            let (dx, dy) = ((x - middle_x) * high, (y - middle_y) * wide);
            dx * dx + dy * dy < wide * wide * high * high
        };
        let all = self.middles.iter().enumerate();
        all.map(|(at, middle)| usize::from(is_in(middle)) << at)
            .sum()
    }

    /// The sign at this place, and the ring that has a line in it.
    fn sign(&self, x: usize, y: usize, filled: Option<usize>) -> Option<(char, Option<usize>)> {
        const DOTS: [[u32; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        let (mut dots, mut line, mut has_fill) = (0, None, false);
        for (right, column) in (0..).zip(DOTS) {
            for (below, dot) in (0..).zip(column) {
                let at = (
                    i64::try_from(x).ok()? * 2 + right,
                    i64::try_from(y).ok()? * 4 + below,
                );
                let here = self.rings_at(at.0, at.1);
                let around = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                let around = around.map(|(dx, dy)| self.rings_at(at.0 + dx, at.1 + dy));
                // In a circle, and beside a dot that isn't.
                let edge = here & !around.into_iter().fold(usize::MAX, |all, one| all & one);
                has_fill |= filled == Some(here);
                if edge > 0 || filled == Some(here) {
                    dots |= dot;
                }
                if edge > 0 {
                    line = (0..self.middles.len()).rev().find(|at| edge >> at & 1 == 1);
                }
            }
        }
        // A sign has one color, and the chosen part is of one piece.
        let line = line.filter(|_| !has_fill);
        Some((char::from_u32(0x2800 + dots)?, line)).filter(|_| dots > 0)
    }

    /// The middle of a part's number, in signs.
    fn place(&self, carriers: usize) -> (usize, usize) {
        // In thousandths of a circle, from the middle of all at the bottom circles' height.
        let (x, y) = match (self.middles.len(), carriers) {
            (3, 0b001) => (0, 1500),
            (3, 0b011) => (-658, 710),
            (3, 0b101) => (658, 710),
            (3, 0b111) => (0, 330),
            (3, 0b010) => (-960, -220),
            (3, 0b100) => (960, -220),
            (3, _) => (0, -420),
            (_, 0b01) => (-1000, 0),
            (_, 0b10) => (1000, 0),
            _ => (0, 0),
        };
        let (wide, high) = self.half;
        let sign = |dots: i64| usize::try_from(dots.max(0)).unwrap_or(0);
        (
            sign((self.across / 2 + x * wide / 1000) / 2),
            sign((self.down - high - y * high / 1000) / 4),
        )
    }
}

/// A count that has to fit into a circle. The list beside it has all of its digits.
fn short(number: usize, room: usize) -> String {
    let whole = count(number);
    if width(&whole) <= room {
        return whole;
    }
    match number {
        0..1_000_000 => format!("{}K", (number + 500) / 1000),
        _ => {
            let tenths = (number + 50_000) / 100_000;
            format!("{}.{}M", tenths / 10, tenths % 10)
        }
    }
}

fn mask(circles: &Circles, pick: &Pick) -> usize {
    let rings = circles.rings.iter().enumerate();
    rings
        .map(|(at, role)| usize::from(pick.carriers.contains(role)) << at)
        .sum()
}

/// The digits that choose something in the list on the screen.
pub(super) fn digits(file: &File) -> Option<&'static str> {
    if file.picture.shelf == Some(Shelf::Charts) {
        return None;
    }
    let all = ["1", "1-2", "1-3", "1-4", "1-5", "1-6", "1-7", "1-8", "1-9"];
    all.get(file.picture.picks().len().clamp(1, 9) - 1).copied()
}

/// Draw the circles from this column on. Gives back how many columns they take.
fn draw_circles(
    circles: &Circles,
    mark: Option<&str>,
    (top, lines): (usize, usize),
    page: &mut Page<'_>,
) -> usize {
    let is_family = circles.rings.len() == 3;
    // The names of a family stand beside the circles, and those of a pair above them.
    let (left, above) = if is_family { (5, 0) } else { (1, 1) };
    let shape = Shape::new(circles.rings.len(), lines - above);
    let chosen = circles.parts.iter().find(|pick| pick.is_chosen);
    let filled = chosen.map(|pick| mask(circles, pick));
    let filled = filled.filter(|carriers| *carriers > 0);
    for y in 0..lines - above {
        for x in 0..shape.signs() {
            if let Some((sign, ring)) = shape.sign(x, y, filled) {
                let ring = ring.and_then(|at| circles.rings.get(at));
                let style = ring.map_or(PLAIN, |role| PLAIN.fg(color(*role)));
                page.put(left + x, top + above + y, &sign.to_string(), style);
            }
        }
    }
    let wide = shape.signs();
    for (at, role) in circles.rings.iter().enumerate() {
        let name = title(*role);
        let (x, y) = match (is_family, at) {
            (true, 0) => (left + wide / 2 + wide * 7 / 24 + 1, 0),
            (true, 1) => (1, lines - 1),
            (true, _) => (left * 2 + wide - width(name) - 1, lines - 1),
            (false, at) => {
                let middle = shape.middles.get(at).map_or(0, |(x, _)| x / 2);
                let middle = usize::try_from(middle).unwrap_or(0);
                (left + middle.saturating_sub(width(name) / 2), 0)
            }
        };
        page.put(x, top + y, name, BOLD.fg(color(*role)));
    }
    for pick in circles.parts.iter().filter(|pick| !pick.is_aside) {
        let (x, y) = shape.place(mask(circles, pick));
        let room = (wide * 6 / 29).max(6);
        let number = pick.count.map(|number| short(number, room));
        let text = number.unwrap_or_else(|| "…".to_owned());
        let style = match pick {
            _ if mark == Some(&pick.id) => MARKED,
            Pick {
                is_chosen: true, ..
            } => BOLD,
            Pick { count: Some(0), .. } => QUIET,
            _ => PLAIN,
        };
        let x = (left + x).saturating_sub(width(&text) / 2);
        page.put(x, top + above + y, &text, OVER.patch(style));
    }
    left * 2 + wide
}

/// A place for a list.
#[derive(Clone, Copy)]
struct Frame {
    x: usize,
    y: usize,
    wide: usize,
    lines: usize,
}

/// One thing to choose, in one line: a sign if it is chosen, its key, who carries it, its name and its
/// count.
fn draw_pick(
    pick: &Pick,
    key: usize,
    circles: &Circles,
    is_marked: bool,
    at: Frame,
    page: &mut Page<'_>,
) {
    let Frame { x, y, wide, .. } = at;
    let style = match pick {
        Pick {
            is_chosen: true, ..
        } => BOLD,
        Pick {
            can_be_chosen: false,
            ..
        } => QUIET,
        _ => PLAIN,
    };
    let is_doubt = is_doubt(pick);
    page.put(x, y, if pick.is_chosen { "▶" } else { " " }, BOLD);
    if key < 9 {
        let style = if pick.can_be_chosen { BOLD } else { QUIET };
        page.put(x + 1, y, &(key + 1).to_string(), style);
    }
    let mut start = x + 3;
    if (!pick.carriers.is_empty() || pick.is_aside) && !is_doubt && !circles.rings.is_empty() {
        for role in circles.rings {
            let has = pick.carriers.contains(role);
            let (sign, style) = if has {
                ("●", PLAIN.fg(color(*role)))
            } else {
                ("○", QUIET)
            };
            page.put(start, y, sign, style);
            start += 1;
        }
        start += 1;
    }
    if is_doubt {
        start += 2;
    }
    let number = match pick.count {
        // Nobody counts it before it is asked, because it needs a gene for each variant.
        None if pick.id == TWO_HITS => "not counted".to_owned(),
        _ => number(pick),
    };
    let end = (x + wide).saturating_sub(width(&number));
    let name = cut(&pick.name, end.saturating_sub(start + 1));
    page.put(start, y, &name, style);
    page.put(end, y, &number, style);
    if is_marked {
        page.mark_part(x + 1, y, wide.saturating_sub(1));
    }
}

fn draw_list(
    picks: &[&Pick],
    circles: &Circles,
    mark: Option<usize>,
    at: Frame,
    page: &mut Page<'_>,
) {
    // What no circle shows can share a line if there is one too few.
    let aside = picks.iter().filter(|pick| pick.is_aside && !is_doubt(pick));
    let is_close = picks.len() == at.lines + 1 && aside.count() == 2;
    let total = picks.len() - usize::from(is_close);
    let chosen = picks.iter().position(|pick| pick.is_chosen);
    let shown = in_sight(mark.or(chosen), total, at, page);
    for (y, one) in shown.clone().enumerate() {
        let Some(pick) = picks.get(one) else { continue };
        let line = Frame {
            y: at.y + y,
            lines: 1,
            ..at
        };
        let next = picks.get(one + 1).filter(|_| is_close && one + 1 == total);
        let Some(next) = next else {
            draw_pick(pick, one, circles, mark == Some(one), line, page);
            continue;
        };
        // They have no carriers to show, so that both names have room.
        let bare = Circles {
            rings: &[],
            ..circles.clone()
        };
        let wide = 3 + width(&pick.name) + 1 + width(&number(pick));
        let rest = Frame {
            x: at.x + wide + 1,
            wide: at.wide.saturating_sub(wide + 1),
            ..line
        };
        let first = Frame { wide, ..line };
        draw_pick(pick, one, &bare, mark == Some(one), first, page);
        draw_pick(next, one + 1, &bare, mark == Some(one + 1), rest, page);
    }
}

/// The lines of a list that there is room for, with this one among them. Arrows beside them say
/// that there are more.
fn in_sight(one: Option<usize>, total: usize, at: Frame, page: &mut Page<'_>) -> Range<usize> {
    let mut cursor = Cursor {
        mark: one.unwrap_or(0),
        top: 0,
    };
    let shown = cursor.fit(total, at.lines);
    let end = at.x + at.wide;
    if shown.start > 0 {
        page.put(end, at.y, "↑", BOLD);
    }
    if shown.end < total {
        page.put(end, (at.y + at.lines).saturating_sub(1), "↓", BOLD);
    }
    shown
}

/// An answer that isn't certain stands under its question.
fn is_doubt(pick: &Pick) -> bool {
    pick.id.contains('-')
}

fn number(pick: &Pick) -> String {
    pick.count.map_or_else(|| "…".to_owned(), count)
}

/// One chart. The longest bar is as long as there is room.
fn draw_bars(chart: &Bars, name_room: usize, mark: Option<usize>, at: Frame, page: &mut Page<'_>) {
    let chosen = chart.bars.iter().position(|pick| pick.is_chosen);
    let shown = in_sight(mark.or(chosen), chart.bars.len(), at, page);
    let numbers = chart.bars.iter().filter_map(|pick| pick.count);
    let widest = numbers.map(|number| width(&count(number))).max();
    let widest = widest.unwrap_or(1);
    let room = at.wide.saturating_sub(name_room + widest + 3);
    let bars = chart.bars.iter().filter(|pick| !pick.is_aside);
    let most = bars.filter_map(|pick| pick.count).max().unwrap_or(0).max(1);
    let lines = chart.bars.iter().enumerate();
    for (y, (line, pick)) in lines.skip(shown.start).take(shown.len()).enumerate() {
        let (x, y) = (at.x, at.y + y);
        let style = match pick {
            Pick {
                is_chosen: true, ..
            } => BOLD,
            Pick {
                can_be_chosen: false,
                ..
            } => QUIET,
            _ => PLAIN,
        };
        page.put(x, y, if pick.is_chosen { "▶" } else { " " }, BOLD);
        let number = number(pick);
        let name = cut(&pick.name, at.wide.saturating_sub(width(&number) + 2));
        page.put(x + 1, y, &name, style);
        if !pick.is_aside {
            let long = pick.count.unwrap_or(0) * room;
            let bar = "█".repeat(long.div_ceil(most));
            page.put(x + 1 + name_room + 1, y, &bar, style);
        }
        page.put(
            (x + at.wide).saturating_sub(width(&number)),
            y,
            &number,
            style,
        );
        if mark == Some(line) {
            page.mark_part(x + 1, y, at.wide.saturating_sub(1));
        }
    }
}

fn draw_shelves(file: &File, at: Frame, page: &mut Page<'_>) {
    let picture = &file.picture;
    let shelves = shelves(&file.view);
    let has_both = shelves.contains(&Shelf::Tumor) && shelves.contains(&Shelf::Family);
    let name = |shelf: &Shelf| match shelf {
        Shelf::Family if has_both => "Family",
        Shelf::Tumor if has_both => "Tumor",
        Shelf::Family | Shelf::Tumor => "Parts",
        Shelf::Questions => "Questions",
        Shelf::Charts => "Charts",
    };
    let names: usize = shelves.iter().map(|shelf| width(name(shelf))).sum();
    // Numbers that can still grow must say so, and that has to fit behind the names.
    let gap = if names + 2 * shelves.len() + width(SO_FAR) < at.wide {
        2
    } else {
        1
    };
    let mut x = at.x + 1;
    for shelf in &shelves {
        let name = name(shelf);
        let style = if picture.shelf == Some(*shelf) {
            BOLD.add_modifier(Modifier::UNDERLINED)
        } else {
            QUIET
        };
        page.put(x, at.y, name, style);
        x += width(name) + gap;
    }
    let is_so_far = picture.circles.as_ref().is_some_and(|one| one.is_so_far);
    let bars = picture.bars.iter().flatten();
    let is_so_far = is_so_far || bars.clone().any(|one| one.is_so_far && !one.needs_look_ups);
    let says = match picture.mark {
        _ if is_so_far => SO_FAR,
        None => "Tab leads here",
        Some(_) => "",
    };
    let end = at.x + at.wide;
    if x + width(says) <= end {
        let style = if is_so_far { DOUBT } else { QUIET };
        page.put(end - width(says), at.y, says, style);
    }
}

/// The circles at the left, and one of the lists at the right.
pub(super) fn draw(file: &File, top: usize, page: &mut Page<'_>) {
    let (picture, room) = (&file.picture, page.room());
    let Some(circles) = &picture.circles else {
        return;
    };
    let height = picture.height(&file.view, room);
    if height == 0 {
        return;
    }
    // A blank line before the table, if there is room.
    let height = height - usize::from(height > 9 && !picture.is_alone(room));
    let picks = picture.picks();
    let mark = picture.mark.map(|cursor| cursor.mark);
    let marked = mark.and_then(|at| picks.get(at));
    let start = if picture.is_alone(room) {
        0
    } else {
        let marked = marked.map(|pick| pick.id.as_str());
        draw_circles(circles, marked, (top, height), page) + 1
    };
    let is_chart = picture.shelf == Some(Shelf::Charts);
    let wide = page.width().saturating_sub(start + 1);
    let at = Frame {
        x: start,
        y: top,
        wide: wide.min(if is_chart { 2 * WIDEST } else { WIDEST }),
        lines: height.saturating_sub(1),
    };
    draw_shelves(file, at, page);
    let at = Frame { y: top + 1, ..at };
    if let Some([shares, effects]) = &picture.bars {
        return draw_charts(shares, effects, mark, at, page);
    }
    draw_list(&picks, circles, mark, at, page);
}

fn draw_charts(shares: &Bars, effects: &Bars, mark: Option<usize>, at: Frame, page: &mut Page<'_>) {
    let half = at.wide * 9 / 20;
    let left = Frame { wide: half, ..at };
    let right = Frame {
        x: at.x + half + 1,
        wide: at.wide.saturating_sub(half + 1),
        ..at
    };
    page.put(left.x + 1, left.y, &cut(shares.title, half), QUIET);
    let below = Frame {
        y: left.y + 1,
        lines: left.lines.saturating_sub(1),
        ..left
    };
    draw_bars(shares, 6, mark, below, page);
    if effects.needs_look_ups {
        for (y, text) in ["Effects have to be", "looked up. l asks."]
            .iter()
            .enumerate()
        {
            page.put(right.x + 1, right.y + 1 + y, text, QUIET);
        }
        return;
    }
    let mark = mark.and_then(|at| at.checked_sub(shares.bars.len()));
    draw_bars(effects, 11, mark, right, page);
}

/// What the marked line means, or why it can't be chosen.
pub(super) fn about(file: &File) -> Option<&'static str> {
    let mark = file.picture.mark?;
    let picks = file.picture.picks();
    let marked = picks.get(mark.mark)?;
    let refusal = file.picture.circles.as_ref()?.refusal;
    refusal.filter(|_| !marked.can_be_chosen).or(marked.about)
}

/// The keys that work while a line of the lists is marked.
pub(super) fn keys(file: &File) -> Vec<(&'static str, &'static str)> {
    let picks = file.picture.picks();
    let marked = file.picture.mark.and_then(|at| picks.get(at.mark));
    let does = match marked {
        Some(pick) if pick.is_chosen => "show all again",
        _ => "show only these",
    };
    vec![
        ("↑↓", "move"),
        ("Enter", does),
        ("Esc", "to the table"),
        ("← →", "other lists"),
        ("v", "hide"),
    ]
}

/// What is chosen, and how to come back.
pub(super) fn draw_choice(file: &File, y: usize, page: &mut Page<'_>) {
    let circles = file.picture.circles.as_ref();
    let back = match circles.map(|one| (one.home, one.rings.len())) {
        Some((home, 3)) => format!("Esc shows the {}", home.to_lowercase()),
        Some((home, _)) => format!("Esc shows {}", home.to_lowercase()),
        None => "Esc shows all".to_owned(),
    };
    let end = page.put_right(y, &back, QUIET);
    page.put(1, y, "Only", QUIET);
    let picks: Vec<_> = file.view.picks().collect();
    let mut said = picks.join(" · ");
    page.put(9, y, &cut(&said, end.saturating_sub(11)), BOLD);
    if !file.view.typed().is_empty() {
        if !said.is_empty() {
            page.put(9 + width(&said), y, " · ", PLAIN);
            said += " · ";
        }
        let x = 9 + width(&said);
        page.put(
            x,
            y,
            &cut(&file.view.typed_filter(), end.saturating_sub(x + 2)),
            PLAIN,
        );
    }
}
