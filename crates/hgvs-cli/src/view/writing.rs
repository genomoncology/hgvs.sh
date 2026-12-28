//! The line in which somebody writes a filter, and the list of what can come next.

use super::app::{Cursor, Move, Place};
use super::draw::Room;
use super::line::Line;
use hgvs_sh::{VcfView, filter::FilterError, vcf::Offers};
use ratatui::crossterm::event::KeyCode;

/// A filter while it is written. Whatever works is in force at once.
#[derive(Debug)]
pub(super) struct Writing {
    pub(super) line: Line,
    /// Why the text can't be used. Then the last one that worked is in force.
    pub(super) fault: Option<FilterError>,
    pub(super) offers: Option<Offers>,
    /// The marked line of the list. None while somebody writes.
    pub(super) mark: Option<Cursor>,
    /// What to go back to.
    pub(super) before: Place,
    /// Enter wants to hear about a mistake, also about one that the next letter may mend.
    insists: bool,
}

/// What a key leads to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum After {
    Goes,
    /// The filter is as somebody wants it.
    Kept,
    /// The one from before should be back.
    Dropped,
    /// It needs look-ups, and nobody said yes to them.
    Asks,
}

impl Writing {
    pub(super) fn new(view: &VcfView, before: Place) -> Self {
        let text = Self::begun(view);
        Self {
            line: Line::new(text),
            fault: None,
            offers: None,
            mark: None,
            before,
            insists: false,
        }
    }

    fn begun(view: &VcfView) -> String {
        // After a blank, the list is about what follows and not about the last word.
        match view.typed() {
            "" => String::new(),
            before => format!("{before} "),
        }
    }

    pub(super) fn fetch(&mut self, view: &mut VcfView) -> bool {
        let before = self.offers.take();
        self.offers = view.offers(self.typed());
        self.follow(before.as_ref());
        !self
            .offers
            .as_ref()
            .is_some_and(|offers| offers.is_counting)
    }

    /// With other counts the list can have another order. The mark stays on what it is on, and goes
    /// if that is gone: Enter must not take something else.
    fn follow(&mut self, before: Option<&Offers>) {
        let (Some(cursor), Some(before)) = (self.mark, before) else {
            return;
        };
        let mut now = self.offers.iter().flat_map(|offers| &offers.list);
        let at = match before.list.get(cursor.mark) {
            Some(marked) => now.position(|offer| offer.text == marked.text),
            // The conditions stand below the offers.
            None => Some(cursor.mark - before.list.len() + now.count()),
        };
        self.mark = at.map(|mark| Cursor { mark, ..cursor });
    }

    /// The text up to where one writes.
    fn typed(&self) -> &str {
        self.line.head()
    }

    /// The conditions that can be taken out, below the offers. While a mistake stands in the text,
    /// they aren't those that one sees.
    pub(super) fn conditions<'v>(&self, view: &'v VcfView) -> Vec<&'v str> {
        match self.line.text.trim() == view.typed() {
            true => view.conditions().collect(),
            false => Vec::new(),
        }
    }

    fn offered(&self) -> usize {
        self.offers.as_ref().map_or(0, |offers| offers.list.len())
    }

    /// How long the list is.
    pub(super) fn total(&self, view: &VcfView) -> usize {
        self.offered() + self.conditions(view).len()
    }

    /// The mistake, unless it is only that somebody hasn't written on yet.
    pub(super) fn mistake(&self) -> Option<&FilterError> {
        let fault = self.fault.as_ref()?;
        let Some(offers) = self.offers.as_ref().filter(|_| !self.insists) else {
            return Some(fault);
        };
        let count = |text: Option<&str>| text.unwrap_or_default().chars().count();
        let is_here = fault.position > count(self.line.text.get(..offers.from));
        let word = self
            .line
            .text
            .get(offers.from..self.line.at)
            .unwrap_or_default();
        let is_whole = offers.list.iter().any(|offer| offer.text == word);
        let goes_on = if fault.length == 0 {
            !offers.list.is_empty() || !offers.about.is_empty()
        } else {
            !offers.list.is_empty() && !is_whole
        };
        (!is_here || !goes_on && !offers.is_counting).then_some(fault)
    }

    pub(super) fn press(&mut self, code: KeyCode, view: &mut VcfView, room: Room) -> After {
        let page = room.offers();
        if let Some(way) = Move::of(code, true)
            && !matches!(way, Move::Start | Move::End)
        {
            self.go(way, page, self.total(view));
            return After::Goes;
        }
        match code {
            KeyCode::Esc => return After::Dropped,
            KeyCode::Enter if self.mark.is_none() && self.fault.is_none() => return After::Kept,
            KeyCode::Enter if self.mark.is_none() => {
                self.insists = true;
                if view.look_ups().address.is_none() && VcfView::needs_look_ups(&self.line.text) {
                    return After::Asks;
                }
            }
            KeyCode::Enter | KeyCode::Tab => self.take(view),
            _ if self.line.press(code) => self.change(view),
            _ => {}
        }
        if !matches!(code, KeyCode::Enter) {
            self.mark = None;
        }
        After::Goes
    }

    /// Down leads into the list, and up out of it again.
    fn go(&mut self, way: Move, page: usize, total: usize) {
        let mut cursor = match (self.mark, way) {
            (_, _) if total == 0 => return,
            (None, Move::Up | Move::PageUp) => return,
            (None, _) => return self.mark = Some(Cursor::default()),
            (Some(cursor), Move::Up) if cursor.mark == 0 => return self.mark = None,
            (Some(cursor), _) => cursor,
        };
        cursor.go(way, page);
        cursor.fit(total, page);
        self.mark = Some(cursor);
    }

    /// Take what is marked, or else the first.
    fn take(&mut self, view: &mut VcfView) {
        let at = self.mark.map_or(0, |cursor| cursor.mark);
        let Some(offers) = &self.offers else { return };
        if let Some(offer) = offers.list.get(at) {
            let rest = self
                .line
                .text
                .get(self.line.at..)
                .unwrap_or_default()
                .trim_start();
            let head = offers.take(self.typed(), offer);
            self.line.at = head.len();
            self.line.text = head + rest;
            self.change(view);
        } else if self.mark.is_some() {
            // The engine cuts it out, whatever stands in it.
            let left = view.remove_condition(at - offers.list.len());
            if left.is_ok() {
                self.line = Line::new(Self::begun(view));
                self.fault = None;
            }
        }
        self.mark = None;
        self.offers = None;
    }

    /// Put the text in force, if it works.
    pub(super) fn change(&mut self, view: &mut VcfView) {
        self.insists = false;
        self.fault = view.set_filter(&self.line.text).err();
        // They were for the text before.
        self.offers = None;
    }
}
