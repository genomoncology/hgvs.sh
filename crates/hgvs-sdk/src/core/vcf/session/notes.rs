//! A person's own notes on the variants of the open file, and which of them a file holds already.

use super::super::{NoteField, Row, as_note};
use super::run::Place;
use super::scan::Contents;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// A note with its variant, so that it can be told even when the file can't be read any more.
#[derive(Clone, Debug, Serialize)]
pub(super) struct Noted {
    /// The number of its row in the file.
    row: usize,
    chromosome: String,
    position: u64,
    r#ref: String,
    alt: String,
    pub(super) note: String,
}

/// A note as the page is told.
#[derive(Debug, Serialize)]
pub struct Told<'a> {
    #[serde(flatten)]
    noted: &'a Noted,
    /// Whether the file that was opened, or one that was saved since, holds it.
    saved: bool,
}

/// How many variants have a note, and for how many no file holds what it says now.
#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Counts {
    variants: usize,
    unsaved: usize,
}

#[derive(Debug, Default)]
pub(super) struct Notes {
    pub(super) field: NoteField,
    /// How many rows were looked at for notes. The file may be read again from its start.
    rows: usize,
    now: BTreeMap<Place, Noted>,
    held: BTreeMap<Place, String>,
    /// Where those two differ.
    unsaved: BTreeSet<Place>,
}

impl Notes {
    /// The header is read.
    pub(super) fn begin(&mut self, field: &NoteField) {
        if self.rows == 0 {
            self.field = field.clone();
        }
    }

    /// Take what the last row of the contents holds, whose text this is.
    pub(super) fn read(&mut self, contents: &Contents, text: &str) {
        let rows = contents.columns.rows();
        if rows <= self.rows {
            return;
        }
        self.rows = rows;
        if !NoteField::may_be_in(text) {
            return;
        }
        let number = contents.unreadable.number(rows - 1);
        let (Ok(row), Some(place)) = (Row::parse(text, number), contents.columns.row_at(rows - 1))
        else {
            return;
        };
        if self.field.see(row.info) {
            self.drop_read();
        }
        let notes = self.field.read(row.info, place.alleles.len());
        for (index, note) in place.alleles.zip(notes) {
            if !note.is_empty() {
                let place = (place.block, index);
                self.held.insert(place, note.clone());
                self.put(contents, place, note);
            }
        }
    }

    /// What was read so far was another program's. What a person wrote since stays.
    fn drop_read(&mut self) {
        for (place, text) in std::mem::take(&mut self.held) {
            if self.get(place) == text {
                self.now.remove(&place);
            }
            self.compare(place);
        }
    }

    fn put(&mut self, contents: &Contents, place: Place, note: String) {
        let Some(allele) = contents.columns.allele(place.0, place.1) else {
            return;
        };
        let row = contents.columns.row_of(place.0, place.1);
        let of = allele.row();
        let noted = Noted {
            row: row.map_or(0, |row| contents.unreadable.number(row.row)),
            chromosome: of.chrom.to_owned(),
            position: of.pos,
            r#ref: of.ref_allele.to_owned(),
            alt: allele.alt.to_owned(),
            note,
        };
        self.now.insert(place, noted);
    }

    /// Write a note, or remove it with an empty text.
    pub(super) fn set(&mut self, contents: &Contents, place: Place, text: &str) {
        let note = as_note(text);
        if note.is_empty() {
            self.now.remove(&place);
        } else {
            self.put(contents, place, note);
        }
        self.compare(place);
    }

    fn compare(&mut self, place: Place) {
        let held = self.held.get(&place).map_or("", String::as_str);
        if held == self.get(place) {
            self.unsaved.remove(&place);
        } else {
            self.unsaved.insert(place);
        }
    }

    /// The note on a variant, or nothing.
    pub(super) fn get(&self, place: Place) -> &str {
        self.now.get(&place).map_or("", |noted| &noted.note)
    }

    pub(super) fn places(&self) -> impl Iterator<Item = Place> {
        self.now.keys().copied()
    }

    pub(super) fn all(&self) -> Vec<Told<'_>> {
        let told = self.now.iter().map(|(place, noted)| Told {
            noted,
            saved: !self.unsaved.contains(place),
        });
        told.collect()
    }

    pub(super) fn counts(&self) -> Counts {
        Counts {
            variants: self.now.len(),
            unsaved: self.unsaved.len(),
        }
    }

    /// The texts of all, as a file that is saved now has them.
    pub(super) fn texts(&self) -> BTreeMap<Place, String> {
        let texts = self.now.iter();
        texts
            .map(|(place, noted)| (*place, noted.note.clone()))
            .collect()
    }

    /// A file with these notes is saved. `is_in_it` says whether it has the variant.
    pub(super) fn hold(
        &mut self,
        saved: &BTreeMap<Place, String>,
        is_in_it: impl Fn(Place) -> bool,
    ) {
        for (place, note) in saved {
            if is_in_it(*place) {
                self.held.insert(*place, note.clone());
            }
        }
        // A note that was removed is in no row of it, whether it has the row or not.
        self.held.retain(|place, _| saved.contains_key(place));
        let places: BTreeSet<_> = self.held.keys().chain(self.now.keys()).copied().collect();
        self.unsaved.retain(|place| places.contains(place));
        for place in places {
            self.compare(place);
        }
    }
}
