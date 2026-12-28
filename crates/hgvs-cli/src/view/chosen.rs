//! Which columns the table has, and in which order.

use super::app::{Cursor, Move};
use super::draw::Room;
use hgvs_sh::vcf::ViewColumn;
use ratatui::crossterm::event::KeyCode;

/// The columns of a file, by their places in the package's list.
#[derive(Clone, Debug, Default)]
pub(super) struct Chosen {
    /// Each with whether it is shown.
    pub(super) all: Vec<(usize, bool)>,
    /// Whether somebody chose. Until then those come first that say whether a row matters.
    pub(super) is_own: bool,
}

impl Chosen {
    pub(super) fn normal(count: usize) -> Self {
        Self {
            all: (0..count).map(|at| (at, true)).collect(),
            is_own: false,
        }
    }

    /// The same columns in another list of the package, with those that are new behind the first.
    pub(super) fn follow(&self, before: &[ViewColumn], now: &[ViewColumn]) -> Self {
        if !self.is_own {
            return Self::normal(now.len());
        }
        let place = |at: usize| now.iter().position(|one| Some(one) == before.get(at));
        let kept = self.all.iter();
        let mut all: Vec<_> = kept
            .filter_map(|(at, on)| Some((place(*at)?, *on)))
            .collect();
        let new = now.iter().enumerate();
        let new = new
            .filter(|(_, one)| !before.contains(one))
            .map(|(at, _)| (at, true));
        let behind = 1.min(all.len());
        all.splice(behind..behind, new.collect::<Vec<_>>());
        Self { all, is_own: true }
    }

    /// A key in the list of them. False once somebody is done.
    pub(super) fn press(
        &mut self,
        cursor: &mut Cursor,
        code: KeyCode,
        room: Room,
        notice: &mut Option<String>,
    ) -> bool {
        if let Some(way) = Move::of(code, false) {
            cursor.go(way, room.text());
            cursor.fit(self.all.len(), room.text());
            return true;
        }
        let at = cursor.mark;
        let is_last = self.all.iter().filter(|(_, is_shown)| *is_shown).count() == 1;
        match code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('c') => return false,
            KeyCode::Char(' ') => match self.all.get_mut(at) {
                Some((_, true)) if is_last => {
                    *notice = Some("One column has to stay.".to_owned());
                }
                Some((_, is_shown)) => {
                    *is_shown = !*is_shown;
                    self.is_own = true;
                }
                None => {}
            },
            KeyCode::Left if at > 0 => {
                self.all.swap(at, at - 1);
                cursor.mark -= 1;
                self.is_own = true;
            }
            KeyCode::Right if at + 1 < self.all.len() => {
                self.all.swap(at, at + 1);
                cursor.mark += 1;
                self.is_own = true;
            }
            KeyCode::Char('r') => *self = Self::normal(self.all.len()),
            _ => {}
        }
        cursor.fit(self.all.len(), room.text());
        true
    }
}
