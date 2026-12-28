//! A person's own notes on the variants of the open file, and which of them a file holds already.

use super::super::super::cells;
use super::super::{NoteField, Row, as_note};
use super::run::Place;
use super::scan::Contents;
use serde::Serialize;
use std::collections::BTreeMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

/// One surviving file's text for an allele. Zero names the opened file.
#[derive(Clone, Debug)]
struct CopyOnFile {
    target: Option<u32>,
    text: String,
    /// A table can't keep line breaks and tabs.
    is_table: bool,
}

/// What a file that was written to its end holds, until the caller confirms it.
#[derive(Debug)]
pub(super) struct Written {
    pub(super) notes: BTreeMap<Place, String>,
    pub(super) is_table: bool,
}

/// A note with its variant, so that it can be told even when the file can't be read any more.
#[derive(Clone, Debug, Serialize)]
pub(super) struct Noted {
    /// The number of its row in the file.
    row: usize,
    chromosome: String,
    position: u64,
    r#ref: String,
    alt: String,
    note: String,
    /// The ID of the row, and a mark for the whole row. They tell rows of one variant apart.
    #[serde(skip)]
    id: String,
    #[serde(skip)]
    line: u64,
    /// Oldest first. None for a fresh draft. An empty list means the last copy was
    /// overwritten without this allele, which does not prove a removal was saved.
    #[serde(skip)]
    held: Option<Vec<CopyOnFile>>,
}

impl Noted {
    fn saved(&self) -> bool {
        match &self.held {
            None => self.note.is_empty(),
            Some(copies) => self.is_in(copies),
        }
    }

    /// Whether the newest copy holds the note. A table that only flattened it hides no exact copy.
    fn is_in(&self, copies: &[CopyOnFile]) -> bool {
        let flat = cells::unquoted(&self.note);
        for copy in copies.iter().rev() {
            if copy.text == self.note {
                return true;
            }
            if !copy.is_table || copy.text != flat {
                return false;
            }
        }
        false
    }
}

/// An allele that fits a note from another opening of the file, and whether the ID and the whole row
/// are the same.
type Fit = (Place, bool, bool);

/// It differs for rows that differ, and is short, because a file can have many notes and long rows.
pub(super) fn mark(line: &str) -> u64 {
    std::hash::BuildHasher::hash_one(&BuildHasherDefault::<DefaultHasher>::default(), line)
}

fn only_fit(fits: &[Fit]) -> Option<Place> {
    let mut fits = fits.to_vec();
    for is_same in [|fit: &Fit| fit.1, |fit: &Fit| fit.2] {
        if fits.len() > 1 && fits.iter().any(is_same) {
            fits.retain(is_same);
        }
    }
    match fits.as_slice() {
        [(place, ..)] => Some(*place),
        _ => None,
    }
}

/// A current note or a pending removal.
#[derive(Debug, Serialize)]
pub struct Told<'a> {
    #[serde(flatten)]
    noted: &'a Noted,
    /// Whether the last file covering this allele holds this text.
    saved: bool,
}

/// The same counts and notes as in progress and the list, immediately after confirmation.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmed<'a> {
    pub my_notes: Counts,
    pub notes: Vec<Told<'a>>,
}

/// How many variants have a note, and how many differ from the last confirmed text.
#[derive(Clone, Copy, Debug, Serialize, schemars::JsonSchema)]
pub struct Counts {
    pub variants: usize,
    pub unsaved: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Notes {
    pub(super) field: NoteField,
    /// How many rows were looked at for notes. The file may be read again from its start.
    rows: usize,
    by_place: BTreeMap<Place, Noted>,
    /// Notes from another opening of the file that have no row, or none yet. Until the whole file is
    /// read nobody knows whether only one fits.
    loose: Vec<(Noted, Vec<Fit>)>,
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
        if self.loose.is_empty() && !NoteField::may_be_in(text) {
            return;
        }
        let number = contents.unreadable.number(rows - 1);
        let (Ok(row), Some(place)) = (Row::parse(text, number), contents.columns.row_at(rows - 1))
        else {
            return;
        };
        for (index, alt) in place.alleles.clone().zip(row.alleles()) {
            for (noted, fits) in &mut self.loose {
                let is_it = row.chrom == noted.chromosome
                    && row.pos == noted.position
                    && row.ref_allele == noted.r#ref
                    && alt == noted.alt;
                // Two rows with IDs that differ are two rows.
                let has_id = [&*noted.id, "."].contains(&row.id) || noted.id == ".";
                if is_it && has_id {
                    let is_same = (noted.id == row.id, noted.line == mark(text));
                    fits.push(((place.block, index), is_same.0, is_same.1));
                }
            }
        }
        if self.field.see(row.info) {
            self.drop_read();
        }
        let notes = self.field.read(row.info, place.alleles.len());
        for (index, note) in place.alleles.zip(notes) {
            if !note.is_empty() {
                let place = (place.block, index);
                self.put(contents, place, note.clone(), mark(text), Some(note));
            }
        }
    }

    /// What was read so far was another program's. What a person wrote since stays.
    fn drop_read(&mut self) {
        self.by_place.retain(|_, noted| {
            if noted.saved() {
                return false;
            }
            noted.held = None;
            !noted.note.is_empty()
        });
    }

    fn put(
        &mut self,
        contents: &Contents,
        place: Place,
        note: String,
        line: u64,
        held: Option<String>,
    ) {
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
            id: of.id.to_owned(),
            line,
            held: held.map(|text| {
                vec![CopyOnFile {
                    target: Some(0),
                    text,
                    is_table: false,
                }]
            }),
        };
        self.by_place.insert(place, noted);
    }

    /// Write a note, or remove it with an empty text.
    pub(super) fn set(&mut self, contents: &Contents, place: Place, text: &str, line: u64) {
        let note = as_note(text);
        if let Some(noted) = self.by_place.get_mut(&place) {
            // A draft erased now may still be in a stream awaiting confirmation.
            noted.note = note;
        } else if !note.is_empty() {
            self.put(contents, place, note, line, None);
        }
    }

    /// The current text and whether it agrees with the last file covering this allele.
    pub(super) fn get(&self, place: Place) -> (&str, bool) {
        self.by_place
            .get(&place)
            .map_or(("", true), |n| (&n.note, n.saved()))
    }

    pub(super) fn places(&self) -> impl Iterator<Item = Place> + '_ {
        self.by_place
            .iter()
            .filter_map(|(&place, n)| (!n.note.is_empty()).then_some(place))
    }

    /// The file is read. Give each note to its row, if only one fits, no other note wants that
    /// too, and nobody has written there since. False if there was none to give.
    pub(super) fn place(&mut self, contents: &Contents) -> bool {
        let wanted: Vec<_> = self.loose.iter().map(|(_, fits)| only_fit(fits)).collect();
        let loose = std::mem::take(&mut self.loose).into_iter();
        for (one, place) in loose.zip(&wanted) {
            let is_free = wanted.iter().filter(|other| *other == place).count() == 1;
            match place.filter(|place| is_free && self.get(*place).1) {
                Some(place) => self.set(contents, place, &one.0.note, one.0.line),
                None => self.loose.push(one),
            }
        }
        !wanted.is_empty()
    }

    fn each(&self) -> impl Iterator<Item = &Noted> {
        let loose = self.loose.iter().map(|(noted, _)| noted);
        self.by_place.values().chain(loose)
    }

    fn each_mut(&mut self) -> impl Iterator<Item = &mut Noted> {
        let loose = self.loose.iter_mut().map(|(noted, _)| noted);
        self.by_place.values_mut().chain(loose)
    }

    pub(super) fn all(&self) -> Vec<Told<'_>> {
        self.each()
            .filter_map(|noted| {
                let saved = noted.saved();
                (!noted.note.is_empty() || !saved).then_some(Told { noted, saved })
            })
            .collect()
    }

    pub(super) fn counts(&self) -> Counts {
        Counts {
            variants: self.each().filter(|n| !n.note.is_empty()).count(),
            unsaved: self.each().filter(|n| !n.saved()).count(),
        }
    }

    /// Freeze removals too. Only nonempty notes can add hidden rows to the output.
    pub(super) fn texts(&self) -> BTreeMap<Place, String> {
        self.by_place
            .iter()
            .filter(|(_, n)| !n.note.is_empty() || n.held.is_some())
            .map(|(&place, n)| (place, n.note.clone()))
            .collect()
    }

    pub(super) fn hold(
        &mut self,
        target: Option<u32>,
        Written { notes, is_table }: Written,
    ) -> Confirmed<'_> {
        // Replacement covers the entire destination, even rows left out by the filter.
        // Without two known identities we cannot rule out an overwrite.
        for noted in self.each_mut() {
            if let Some(copies) = &mut noted.held {
                copies.retain(|copy| matches!((copy.target, target), (Some(a), Some(b)) if a != b));
            }
        }
        for (place, text) in notes {
            if let Some(noted) = self.by_place.get_mut(&place) {
                let copies = noted.held.get_or_insert_with(Vec::new);
                copies.push(CopyOnFile {
                    target,
                    text,
                    is_table,
                });
            }
        }
        Confirmed {
            my_notes: self.counts(),
            notes: self.all(),
        }
    }
}

native_only! {
    impl Notes {
        /// Take over every change of another opening of the file. They come to their rows once
        /// everything is read.
        pub(crate) fn take_from(&mut self, other: &Self) {
            for noted in other.each().filter(|noted| !noted.saved()) {
                let held = noted.note.is_empty().then(Vec::new);
                self.loose.push((Noted { held, ..noted.clone() }, Vec::new()));
            }
        }

        /// How many notes have no row in this file, or none yet.
        pub(crate) fn loose(&self) -> usize {
            let notes = self.loose.iter().filter(|(noted, _)| !noted.note.is_empty());
            notes.count()
        }

        /// The notes with their variants, for a file that has no rows.
        pub(crate) fn cells(&self) -> Vec<[String; 7]> {
            let written = self.each().filter(|noted| !noted.note.is_empty()).cloned();
            let cells = written.map(|n| {
                let (row, position) = (n.row.to_string(), n.position.to_string());
                [row, n.chromosome, position, n.id, n.r#ref, n.alt, n.note]
            });
            cells.collect()
        }

        /// Such a file is there now. It doesn't say that a note was taken out.
        pub(crate) fn hold_alone(&mut self) {
            for noted in self.each_mut().filter(|n| !n.note.is_empty() || n.held.is_some()) {
                let copy = (!noted.note.is_empty()).then(|| CopyOnFile {
                    target: None,
                    text: noted.note.clone(),
                    is_table: false,
                });
                noted.held = Some(copy.into_iter().collect());
            }
        }
    }
}

/// An owned snapshot of a note or a pending removal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Note {
    pub row: usize,
    pub chromosome: String,
    pub position: u64,
    pub r#ref: String,
    pub alt: String,
    pub note: String,
    pub saved: bool,
}

impl From<Told<'_>> for Note {
    fn from(value: Told<'_>) -> Self {
        let n = value.noted;
        Self {
            row: n.row,
            chromosome: n.chromosome.clone(),
            position: n.position,
            r#ref: n.r#ref.clone(),
            alt: n.alt.clone(),
            note: n.note.clone(),
            saved: value.saved,
        }
    }
}
