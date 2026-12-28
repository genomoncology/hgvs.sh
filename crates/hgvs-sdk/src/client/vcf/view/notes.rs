//! A person's own notes in a view, and the file that they are saved in. Until then they are nowhere
//! else, so everything here either keeps them or says which it can't keep.

use super::super::super::atomic;
use super::super::super::files::{check_place, name_of, publish};
use super::super::incomplete;
use super::{Result, VcfError, VcfView, look_up::rough_time};
use crate::cells::inert;
use crate::vcf::session::{Counts, Form, Format, Note, Saved as Chunk};
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::mpsc::{SyncSender, TrySendError, sync_channel},
    thread::JoinHandle,
};

/// So many pieces may wait for the disk.
const WAITING: usize = 8;
/// Excel reads letters such as ü right only after this mark.
const MARK: &[u8] = "\u{feff}".as_bytes();

/// A sort of file that a [`VcfView`] can be saved as. The name of the file says which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFormat {
    /// A VCF as text.
    Vcf,
    /// A VCF as block gzip.
    PackedVcf,
    /// A table with tabs.
    Tsv,
    /// A table with commas.
    Csv,
    /// An Excel workbook.
    Xlsx,
}

/// Each ending, and how a person calls such a file. The first of a sort is the one that is offered.
const ENDINGS: [(&str, SaveFormat, &str); 6] = [
    (".vcf", SaveFormat::Vcf, "VCF"),
    (".vcf.gz", SaveFormat::PackedVcf, "VCF, packed"),
    (".vcf.bgz", SaveFormat::PackedVcf, "VCF, packed"),
    (".tsv", SaveFormat::Tsv, "Table with tabs (TSV)"),
    (".csv", SaveFormat::Csv, "Table with commas (CSV)"),
    (".xlsx", SaveFormat::Xlsx, "Excel"),
];

impl SaveFormat {
    /// All of them, in the order of a list to choose from.
    pub const ALL: [Self; 5] = [Self::Vcf, Self::PackedVcf, Self::Tsv, Self::Csv, Self::Xlsx];

    /// What a file of this name is, and the name without its ending.
    pub fn of(name: &str) -> Option<(Self, &str)> {
        let lower = name.to_ascii_lowercase();
        let mut endings = ENDINGS.iter();
        let (ending, format, _) = endings.find(|(ending, ..)| lower.ends_with(ending))?;
        Some((*format, name.get(..name.len() - ending.len())?))
    }

    /// The ending for a new name, and how a person calls such a file.
    pub fn ending(self) -> (&'static str, &'static str) {
        let mut endings = ENDINGS.iter().filter(|(_, format, _)| *format == self);
        endings
            .next()
            .map_or(("", ""), |(ending, _, name)| (ending, name))
    }
}

/// What to save of a [`VcfView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveWhat {
    /// The rows of the table.
    Rows,
    /// Of these, those with a note.
    Noted,
    /// Every note with its variant, as a CSV without the rows. That works also when the file changed
    /// or can't be read any more.
    Notes,
}

/// How to save a [`VcfView`], and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAs {
    /// Its ending says what it will be. See [`SaveFormat`].
    pub path: PathBuf,
    /// Which rows, or only the notes.
    pub what: SaveWhat,
    /// Also the variants that have a note and that the filter hides. Without them their notes are
    /// left out too, and stay unsaved.
    pub with_hidden_notes: bool,
    /// With what the service says about each variant. All that is missing is looked up first.
    pub look_up: bool,
    /// Somebody agreed that a file with this name goes.
    pub replace: bool,
}

/// What a saved file will have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeforeSaving {
    /// How many variants, or notes if only these are saved.
    pub variants: usize,
    /// How many variants with a note the filter hides.
    pub hidden_notes: usize,
    /// What it will have, for a person.
    pub says: String,
    /// What it can't have, or has beside the rows of the table, and why.
    pub lacks: Vec<String>,
}

/// How far the saving is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavingNow {
    /// The variants that are written.
    pub done: usize,
    /// All that the file will have. None until that is known.
    pub all: Option<usize>,
    /// False once all is written and the file is about to appear.
    pub can_stop: bool,
    /// Why nothing more comes from the service. See [`VcfView::ask_again_for_saving`].
    pub silence: Option<String>,
}

/// A file that is there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Where it is.
    pub path: PathBuf,
    /// What it has, for a person, such as `2 variants`.
    pub says: String,
}

/// The notes and the saving of one view.
#[derive(Debug, Default)]
pub(super) struct Kept {
    counted: Option<(Form, BeforeSaving)>,
    saving: Option<Saving>,
    result: Option<Result<Saved>>,
    /// Each attempt has its own number.
    last: u64,
}

impl Kept {
    /// Another question has other rows.
    pub(super) fn forget_count(&mut self) {
        self.counted = None;
    }
}

#[derive(Debug)]
enum Piece {
    Bytes(Vec<u8>),
    /// It was all, so the file may appear.
    End,
}

/// The file that is being written. It appears once it is whole, and otherwise nothing stays of it.
#[derive(Debug)]
struct Saving {
    path: PathBuf,
    form: Form,
    is_csv: bool,
    is_first: bool,
    looks_up: bool,
    is_begun: bool,
    is_whole: bool,
    /// For the disk.
    waiting: VecDeque<Piece>,
    disk: Disk,
    variants: usize,
}

/// A disk can be slow, so a thread of its own writes.
#[derive(Debug)]
struct Disk {
    pieces: Option<SyncSender<Piece>>,
    thread: Option<JoinHandle<Result<()>>>,
}

impl Disk {
    fn new(path: PathBuf, replaces: bool) -> io::Result<Self> {
        let (pieces, waiting) = sync_channel(WAITING);
        let write = move || {
            let mut out = atomic::file(&path)?;
            loop {
                match waiting.recv() {
                    Ok(Piece::Bytes(bytes)) => out.write_all(&bytes)?,
                    Ok(Piece::End) => break,
                    // Nobody wants it any more.
                    Err(_) => return Ok(()),
                }
            }
            publish(out, &path, replaces)
        };
        let thread = std::thread::Builder::new().name("hgvs-save".into());
        Ok(Self {
            pieces: Some(pieces),
            thread: Some(thread.spawn(write)?),
        })
    }

    fn is_over(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn end(&mut self) -> Result<()> {
        self.pieces = None;
        let ended = self.thread.take().map(JoinHandle::join);
        ended.map_or(Ok(()), |ended| ended.unwrap_or_else(|_| Err(incomplete())))
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        // Until this is over, half a file could stay.
        let _ = self.end();
    }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    let end = if count == 1 { one } else { many };
    format!("{} {end}", crate::core::grouped(count as u64))
}

/// A cell of a CSV.
fn quoted(cell: &str) -> String {
    match cell.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", cell.replace('"', "\"\"")),
        false => cell.to_owned(),
    }
}

/// Lines with tabs, as lines with commas. No cell of them holds a tab or a line break.
fn as_csv(text: &str) -> String {
    let line = |line: &str| {
        let cells: Vec<_> = line.split('\t').map(quoted).collect();
        cells.join(",") + "\r\n"
    };
    text.lines().map(line).collect()
}

impl SaveAs {
    /// Which file it is, or why it is none.
    fn format(&self) -> Result<SaveFormat> {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let text = match SaveFormat::of(&name).map(|(format, _)| format) {
            Some(SaveFormat::Csv) => return Ok(SaveFormat::Csv),
            _ if self.what == SaveWhat::Notes => {
                "The notes alone are a CSV, so the name has to end in .csv."
            }
            Some(format) => return Ok(format),
            None => "The name has to end in .vcf, .vcf.gz, .tsv, .csv or .xlsx.",
        };
        Err(VcfError::new("usage", text))
    }

    fn form(&self) -> Result<Form> {
        let form = Form::native(!self.look_up, self.format()?.into());
        Ok(form.with_notes(self.what == SaveWhat::Noted, self.with_hidden_notes))
    }
}

impl From<SaveFormat> for Format {
    fn from(format: SaveFormat) -> Self {
        match format {
            SaveFormat::Vcf | SaveFormat::PackedVcf => Self::Vcf,
            SaveFormat::Tsv | SaveFormat::Csv => Self::Tsv,
            SaveFormat::Xlsx => Self::Xlsx,
        }
    }
}

impl VcfView {
    /// Write a note on a variant, by the number of its row and its alternate allele, or take it out
    /// with an empty text. It stands nowhere else until it is saved.
    pub fn set_note(&mut self, row: usize, alt: &str, text: &str) -> Result<()> {
        self.reader.session.set_note(row, alt, text)?;
        self.kept.forget_count();
        Ok(())
    }

    /// How many variants have a note, and how many of these notes aren't in the file that was saved
    /// last, or in the open one before that. A note that was taken out counts until a file has its
    /// row without it.
    pub fn note_counts(&self) -> Counts {
        self.reader.session.note_counts()
    }

    /// The notes that [`note_counts`](Self::note_counts) counts as unsaved, and those that were
    /// taken out. They are there also when the file can't be read any more.
    pub fn unsaved_notes(&self) -> Vec<Note> {
        let notes = self.reader.session.my_notes().into_iter().map(Note::from);
        notes.filter(|note| !note.saved).collect()
    }

    /// Open the file again, because it changed, and take the notes along. Once it is read each comes
    /// to its variant, if exactly one row fits: by the place and the bases, then by the ID, then by
    /// the whole row. The others stay among the [`unsaved_notes`](Self::unsaved_notes).
    pub fn reopen(&self) -> Result<Self> {
        let mut view = Self::open(&self.path)?;
        let session = &mut view.reader.session;
        session.notes.take_from(&self.reader.session.notes);
        Ok(view)
    }

    /// List only the rows with a note, or all again.
    pub fn show_only_notes(&mut self, is_on: bool) {
        if is_on != self.only_notes() {
            self.reader.session.list_only_notes(is_on);
        }
    }

    /// Whether only the rows with a note are listed.
    pub fn only_notes(&self) -> bool {
        self.reader.session.noted().is_some()
    }

    /// How many lines the table has.
    pub fn total(&self) -> usize {
        let noted = self.reader.session.noted();
        noted.unwrap_or_else(|| self.progress().results)
    }

    /// A name beside the file that nothing has yet. `kind` says what is in it.
    pub fn new_name(&self, kind: &str, format: SaveFormat) -> PathBuf {
        let name = self.path.file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        let stem = SaveFormat::of(&name).map_or(&*name, |(_, stem)| stem);
        // A file that was saved here before gets no second word.
        let (before, number) = stem.rsplit_once('-').unwrap_or((stem, ""));
        let is_number = !number.is_empty() && number.bytes().all(|sign| sign.is_ascii_digit());
        let bare = if is_number { before } else { stem };
        let mut kinds = ["-filtered", "-notes", "-copy"].into_iter();
        let stem = kinds
            .find_map(|kind| bare.strip_suffix(kind))
            .unwrap_or(stem);
        let ending = format.ending().0;
        let name = |number: usize| match number {
            1 => format!("{stem}-{kind}{ending}"),
            _ => format!("{stem}-{kind}-{number}{ending}"),
        };
        let mut names = (1..).map(|number| self.path.with_file_name(name(number)));
        let new = names.find(|path| path.symlink_metadata().is_err());
        new.unwrap_or_else(|| self.path.with_file_name(name(1)))
    }

    /// Replies came, so a file will have something else.
    pub(super) fn count_again(&mut self) {
        self.reader.session.forget_size();
        self.kept.forget_count();
    }

    /// What such a file will have. None while that is counted: [`read_on`](Self::read_on) does it.
    pub fn before_saving(&mut self, wish: &SaveAs) -> Result<Option<BeforeSaving>> {
        let form = wish.form()?;
        if wish.what == SaveWhat::Notes {
            let variants = self.note_counts().variants;
            let notes = counted(variants, "note", "notes");
            return Ok(Some(BeforeSaving {
                variants,
                hidden_notes: 0,
                says: format!(
                    "{notes}, each with its variant and without the rest of the row. This can’t be opened here again."
                ),
                lacks: Vec::new(),
            }));
        }
        if let Some((of, known)) = &self.kept.counted
            && *of == form
        {
            return Ok(Some(known.clone()));
        }
        let session = &mut self.reader.session;
        let Some(size) = session.count_to_save(form.clone())? else {
            return Ok(None);
        };
        let variants = session.count_in(&form);
        let mut says = counted(variants, "variant", "variants");
        let noted = form.clone().with_notes(true, wish.with_hidden_notes);
        let noted = session.count_in(&noted);
        if noted > 0 {
            says += &format!(", {noted} with your note");
        }
        says += &match (wish.look_up, size.to_look_up) {
            (false, _) => ". It has what your file has, and nothing that is looked up.".to_owned(),
            (true, 0) => ". All of it is looked up.".to_owned(),
            (true, left) => {
                let service = self.service.as_ref();
                let time = service.and_then(|service| service.time_for(left));
                let time = time.map_or_else(String::new, |time| format!(", {}", rough_time(time)));
                let left = counted(left, "variant", "variants");
                format!(". First {left} to look up{time}.")
            }
        };
        let hidden_notes = session.hidden_noted();
        let before = BeforeSaving {
            variants,
            hidden_notes,
            says,
            lacks: self.lacks(wish, hidden_notes, size.along),
        };
        self.kept.counted = Some((form, before.clone()));
        Ok(Some(before))
    }

    fn lacks(&self, wish: &SaveAs, hidden: usize, along: (Vec<String>, usize)) -> Vec<String> {
        let mut says = Vec::new();
        let (names, more) = along;
        if !names.is_empty() {
            let more = match more {
                0 => String::new(),
                more => format!(" and {} more", crate::core::grouped(more as u64)),
            };
            let names = names.join(", ");
            says.push(format!(
                "Also in the file, beside the rows of your choice: {names}{more}."
            ));
        }
        if hidden > 0 && !wish.with_hidden_notes {
            let notes = counted(hidden, "variant with a note", "variants with a note");
            says.push(format!("The filter hides {notes}. That stays unsaved."));
        }
        let is_vcf = wish
            .format()
            .is_ok_and(|format| Format::from(format) == Format::Vcf);
        let notes = self.reader.session.my_notes().into_iter().map(Note::from);
        let broken = notes
            .filter(|note| note.note.contains(['\n', '\t']))
            .count();
        if !is_vcf && broken > 0 {
            let notes = counted(broken, "note has", "notes have");
            says.push(format!(
                "{notes} line breaks or tabs. A table makes spaces of them, and that counts as unsaved. A VCF keeps them."
            ));
        }
        if is_vcf && self.sorted().is_some() {
            says.push("A VCF keeps the order of your file.".to_owned());
        }
        let loose = self.reader.session.notes.loose();
        if loose > 0 {
            let notes = counted(loose, "note", "notes");
            says.push(format!(
                "Of {notes} nobody can tell the row, because your file changed. Only the notes alone keep that."
            ));
        }
        let bad = self.unreadable().count;
        if bad > 0 {
            let lines = counted(bad, "line of the file", "lines of the file");
            says.push(format!(
                "{lines} can’t be read as a variant and won’t be in it."
            ));
        }
        says
    }

    /// Begin to save the rows of the table with their notes. [`read_on`](Self::read_on) goes on with
    /// it, and [`take_saved`](Self::take_saved) says what came of it. Until the file is whole
    /// nothing stands at its place, or what was there before.
    ///
    /// It fails with `exists` if there is such a file and nobody agreed to replace it. The file that
    /// is open is never written. Another question ends the saving.
    pub fn save_as(&mut self, wish: &SaveAs) -> Result<()> {
        let form = wish.form()?;
        let source = self.path.canonicalize().unwrap_or(self.path.clone());
        check_place(&source, &wish.path, wish.replace)?;
        if self.is_saving() {
            return Err(VcfError::new("busy", "Another file is still being saved."));
        }
        if wish.what == SaveWhat::Notes {
            return self
                .save_notes(wish)
                .map_err(|error| not_saved(&wish.path, &error));
        }
        self.kept.last += 1;
        let failed = |error: io::Error| not_saved(&wish.path, &error.into());
        self.kept.saving = Some(Saving {
            path: wish.path.clone(),
            form,
            is_csv: wish.format()? == SaveFormat::Csv,
            is_first: true,
            looks_up: wish.look_up,
            is_begun: false,
            is_whole: false,
            waiting: VecDeque::new(),
            disk: Disk::new(wish.path.clone(), wish.replace).map_err(failed)?,
            variants: 0,
        });
        self.reader.session.try_again(None);
        Ok(())
    }

    pub(super) fn is_saving(&self) -> bool {
        self.kept.saving.is_some()
    }

    /// How far the saving is. None if nothing is being saved.
    pub fn saving(&self) -> Option<SavingNow> {
        let saving = self.kept.saving.as_ref()?;
        let so_far = self.reader.session.saved_so_far();
        let all = so_far.map(|(_, all)| all);
        Some(SavingNow {
            done: so_far.map_or(0, |(done, _)| done),
            all: if saving.is_whole {
                Some(saving.variants)
            } else {
                all
            },
            can_stop: !saving.is_whole,
            silence: saving.looks_up.then(|| self.silence()).flatten(),
        })
    }

    /// Ask the service once more for what the saved file still needs.
    pub fn ask_again_for_saving(&mut self) {
        self.reader.session.try_again(None);
        if let Some(service) = &mut self.service {
            service.recover();
        }
    }

    /// Don't save after all. Nothing stays of the file.
    pub fn stop_saving(&mut self) {
        // Once it is whole it may stand there already.
        if self
            .kept
            .saving
            .take_if(|saving| !saving.is_whole)
            .is_some()
        {
            self.reader.session.stop_saving(self.kept.last);
        }
    }

    /// The file that was saved, or why there is none. It says so once.
    pub fn take_saved(&mut self) -> Option<Result<Saved>> {
        self.kept.result.take()
    }

    /// The file can't be read any more, so nothing can be saved from it.
    pub(super) fn break_saving(&mut self, error: &VcfError) {
        if let Some(saving) = self.kept.saving.take_if(|saving| !saving.is_whole) {
            self.reader.session.stop_saving(self.kept.last);
            self.kept.result = Some(Err(not_saved(&saving.path, error)));
        }
    }

    /// Hand the next piece to the disk. True if there may be more to do at once.
    pub(super) fn write_on(&mut self) -> bool {
        if self.kept.saving.is_none() {
            return false;
        }
        match self.write_some() {
            Ok(has_more) => has_more,
            Err(error) => {
                if let Some(saving) = self.kept.saving.take() {
                    self.reader.session.stop_saving(self.kept.last);
                    self.kept.result = Some(Err(not_saved(&saving.path, &error)));
                }
                true
            }
        }
    }

    fn write_some(&mut self) -> Result<bool> {
        // What the service has decides which columns there are.
        let is_starting = self.is_starting();
        let (session, id) = (&mut self.reader.session, self.kept.last);
        let saving = self.kept.saving.as_mut().ok_or_else(incomplete)?;
        if saving.disk.is_over() {
            saving.disk.end()?;
            if !saving.is_whole {
                return Err(incomplete());
            }
            return self.finish();
        }
        if !saving.is_begun {
            if is_starting && saving.looks_up {
                return Ok(false);
            }
            saving.is_begun = session.save(id, saving.form.clone())?.is_some();
            return Ok(saving.is_begun);
        }
        if saving.waiting.is_empty() && !saving.is_whole {
            let so_far = session.saved_so_far();
            let Some(chunk) = session.next_saved(id)? else {
                return Ok(false);
            };
            saving.variants = so_far.map_or(saving.variants, |(_, all)| all);
            let is_done = chunk.done;
            let bytes = saving.bytes(chunk);
            saving.is_first = false;
            saving.waiting.push_back(Piece::Bytes(bytes));
            if is_done {
                self.reader.verify()?;
                saving.waiting.push_back(Piece::End);
                saving.is_whole = true;
            }
        }
        let mut has_moved = false;
        while let Some(piece) = saving.waiting.pop_front() {
            let Some(pieces) = &saving.disk.pieces else {
                return Err(incomplete());
            };
            match pieces.try_send(piece) {
                Ok(()) => has_moved = true,
                Err(TrySendError::Full(piece)) => {
                    saving.waiting.push_front(piece);
                    break;
                }
                // It says why once it is over.
                Err(TrySendError::Disconnected(_)) => {
                    saving.disk.end()?;
                    return Err(incomplete());
                }
            }
        }
        Ok(has_moved)
    }

    /// The file stands at its place.
    fn finish(&mut self) -> Result<bool> {
        let saving = self.kept.saving.take().ok_or_else(incomplete)?;
        // Without a name for the place, what other files hold counts no more.
        self.reader.session.confirm_saved(self.kept.last, None)?;
        self.kept.result = Some(Ok(Saved {
            path: saving.path,
            says: counted(saving.variants, "variant", "variants"),
        }));
        Ok(true)
    }

    /// Notes are few, so nobody waits for this.
    fn save_notes(&mut self, wish: &SaveAs) -> Result<()> {
        let notes = self.reader.session.notes.cells();
        let count = notes.len();
        let mut text = "\u{feff}Row,Chromosome,Position,ID,Reference,Alternate,Note\r\n".to_owned();
        for cells in notes {
            let mut safe = cells.each_ref().map(|cell| inert(cell));
            // Line breaks and tabs of a note stay, or it wouldn't be saved.
            let ([.., cell], [.., note]) = (&mut safe, cells);
            let is_formula = cell.starts_with('\'') && !note.starts_with('\'');
            *cell = if is_formula { format!("'{note}") } else { note };
            text += &(safe.map(|cell| quoted(&cell)).join(",") + "\r\n");
        }
        let mut out = atomic::file(&wish.path)?;
        out.write_all(text.as_bytes())?;
        publish(out, &wish.path, wish.replace)?;
        self.reader.session.notes.hold_alone();
        self.kept.result = Some(Ok(Saved {
            path: wish.path.clone(),
            says: counted(count, "note", "notes"),
        }));
        Ok(())
    }
}

impl Saving {
    fn bytes(&self, chunk: Chunk) -> Vec<u8> {
        if let Some(bytes) = chunk.bytes {
            return bytes;
        }
        if !self.is_csv {
            return chunk.text.into_bytes();
        }
        let text = as_csv(&chunk.text).into_bytes();
        // The first one begins with the names of the columns.
        match self.is_first {
            true => [MARK, &text].concat(),
            false => text,
        }
    }
}

fn not_saved(path: &Path, error: &VcfError) -> VcfError {
    let text = format!("{} isn’t saved: {error}", name_of(path));
    VcfError::new(error.code(), text)
}
