//! One line that somebody writes.

use super::draw::{PLAIN, Page, WRONG, clean, signs};
use ratatui::{crossterm::event::KeyCode, style::Modifier, text::Span};

/// The text, and where in it the next letter goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) text: String,
    pub(super) at: usize,
}

impl Line {
    pub(super) fn new(text: String) -> Self {
        Self {
            at: text.len(),
            text,
        }
    }

    /// The text up to where one writes.
    pub(super) fn head(&self) -> &str {
        self.text.get(..self.at).unwrap_or_default()
    }

    pub(super) fn insert(&mut self, text: &str) {
        self.text.insert_str(self.at, text);
        self.at += text.len();
    }

    /// True if the text is another one now.
    pub(super) fn press(&mut self, code: KeyCode) -> bool {
        let rest = self.text.get(self.at..).unwrap_or_default();
        let after = rest.chars().next().map_or(0, char::len_utf8);
        let before = self.head().chars().next_back().map_or(0, char::len_utf8);
        match code {
            KeyCode::Left => self.at -= before,
            KeyCode::Right => self.at += after,
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = self.text.len(),
            KeyCode::Char(sign) => {
                self.insert(sign.encode_utf8(&mut [0; 4]));
                return true;
            }
            KeyCode::Backspace if before > 0 => {
                self.at -= before;
                self.text.remove(self.at);
                return true;
            }
            KeyCode::Delete if after > 0 => {
                self.text.remove(self.at);
                return true;
            }
            _ => {}
        }
        false
    }

    /// Draw it from `x` on in so many columns. A long text moves, so that the place where one writes
    /// is always there. `is_wrong` is asked for each letter, counting from 1.
    pub(super) fn draw(
        &self,
        (x, y): (usize, usize),
        wide: usize,
        is_wrong: impl Fn(usize) -> bool,
        page: &mut Page<'_>,
    ) {
        // A note can have several lines, and each of them must stay.
        let shown = |text: &str| clean(&text.replace('\n', "↵"));
        let signs = signs(&shown(&self.text));
        let head = shown(self.head());
        let at = Span::raw(head.as_str()).styled_graphemes(PLAIN).count();
        // From the place where one writes back, as many as leave a column for it.
        let mut used = 0;
        let before = signs.get(..at).unwrap_or_default().iter().rev();
        let fits = |(_, width): &&(String, usize)| {
            used += width;
            used < wide
        };
        let from = at - before.take_while(fits).count();
        let cursor = |is_here| match is_here {
            true => Modifier::REVERSED,
            false => Modifier::empty(),
        };
        let (mut place, mut letter) = (x, 0);
        for (index, (sign, width)) in signs.iter().enumerate() {
            letter += sign.chars().count();
            if index < from || place + width > x + wide {
                continue;
            }
            let style = if is_wrong(letter) { WRONG } else { PLAIN };
            page.put(place, y, sign, style.add_modifier(cursor(index == at)));
            place += width;
        }
        if at >= signs.len() {
            page.put(place, y, " ", PLAIN.add_modifier(cursor(true)));
        }
    }
}
