//! A VCF on a screen: the first rows at once, and the rest while somebody reads.

use super::super::files::VcfError;
use super::{Reader, Result, open_file};
use crate::cells::is_harmful;
use crate::filter::FilterError;
use crate::vcf::session::{
    Ask, Capabilities, Choices, ChoicesWish, Fault, Named, Session, Step, Unreadables,
    view::{Action, Change, View as Question},
};
use crate::vcf::{
    Column, InFile, Offers, Role, Roles, Typing, ViewColumn, Words, read_filter,
    read_without_lookups,
};
use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod circles;
mod look_up;
mod notes;

pub use circles::{PedFile, Selection};
pub use look_up::{LookUps, LookingUp, rough_time};
pub use notes::{BeforeSaving, SaveAs, SaveFormat, SaveWhat, Saved, SavingNow};

/// No PED file is as large as this.
const LARGEST_PED: u64 = 1 << 20;

/// What the header alone says about a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VcfAbout {
    /// The genome build. None if the header doesn't settle it.
    pub build: Option<String>,
    /// The samples in their order, each with what it is, if the header says so.
    pub people: Vec<(String, Option<Role>)>,
}

/// One line of a viewer's table: an alternate allele of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewRow {
    /// The number of its row in the file, counting from 1.
    pub row: usize,
    /// The alternate allele as the file has it.
    pub alt: String,
    /// The person's own note, or an empty text.
    pub note: String,
    /// In the order of [`VcfView::columns`]. A value that isn't there is a dash.
    pub cells: Vec<String>,
    /// Why the columns that need a lookup are empty, unless the service answered.
    pub state: Option<&'static str>,
}

/// A row that wasn't looked up, and won't be for now.
const NOT_LOOKED_UP: &str = "Not looked up";
const NO_ANSWER: &str = crate::vcf::present::NO_ANSWER;
/// So many lines with their lookups are kept as they stand on the screen.
const KNOWN: usize = 2_000;

/// A VCF that is read while somebody looks at it, however large it is. It contacts no service
/// unless you call [`look_up`](Self::look_up).
///
/// Nothing here waits: [`read_on`](Self::read_on) works for as long as you allow, and what isn't
/// read yet is none.
///
/// ```no_run
/// use hgvs_sh::VcfView;
/// use std::time::Duration;
///
/// let mut file = VcfView::open("family.vcf.gz")?;
/// while file.rows(0, 20).len() < 20 {
///     if !file.read_on(Duration::from_millis(10))? {
///         break;
///     }
/// }
/// # Ok::<(), hgvs_sh::VcfError>(())
/// ```
#[derive(Debug)]
pub struct VcfView {
    path: PathBuf,
    size: u64,
    reader: Reader,
    /// None until the header is read.
    words: Option<Words>,
    about: Option<VcfAbout>,
    columns: Vec<ViewColumn>,
    /// What every question about the file has in common.
    base: Ask,
    /// The filter and the sort in force.
    question: Change,
    values: Option<Values>,
    /// The genome build that somebody named.
    build: Option<String>,
    service: Option<look_up::Service>,
    /// The lines on the screen.
    screen: Range<usize>,
    /// Lines whose lookup is there, by their rows and alleles.
    known: BTreeMap<(usize, usize), ViewRow>,
    /// The PED file that says who is who.
    ped: Option<PedFile>,
    /// The diagrams as they were counted last.
    drawn: Vec<circles::Drawn>,
    /// Those that are counted for somebody who looks at them.
    in_sight: Vec<circles::Sight>,
    kept: notes::Kept,
}

/// The values of a field, as a list to choose from.
#[derive(Debug)]
struct Values {
    field: String,
    /// The letters that they have, if there are too many for one list.
    search: String,
    choices: Choices,
    /// Whether they are for the filter in force and the whole file.
    is_last: bool,
}

impl VcfView {
    /// Open the file without reading any of it.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        #[cfg(windows)]
        crate::disk_path(path)?;
        // Opening a named pipe would wait for somebody to write.
        if !std::fs::metadata(path)?.is_file() {
            let shown = crate::shown_path(path);
            return Err(VcfError::new("usage", format!("{shown} isn't a file.")));
        }
        let (_, file, source) = open_file(path)?;
        let base = Ask::local(&crate::Transcripts::Canonical);
        let size = source.1.size;
        let session = Self::session(size, &base)?;
        Ok(Self {
            size,
            path: path.to_owned(),
            reader: Reader::new(Some(source), session, Box::new(file)),
            words: None,
            about: None,
            columns: Vec::new(),
            base,
            question: Question::default().step(Action::Show, None)?,
            values: None,
            build: None,
            service: None,
            screen: 0..0,
            known: BTreeMap::new(),
            ped: None,
            drawn: Vec::new(),
            in_sight: Vec::new(),
            kept: notes::Kept::default(),
        })
    }

    fn session(size: u64, base: &Ask) -> Result<Session> {
        let mut session = Session::new(size, Named::default(), base.clone())?;
        session.count_along();
        Ok(session)
    }

    /// Read on for about this long. False once there is nothing more to read for now. After a
    /// failure the rows that were read stay, unless the file changed: open it again then.
    pub fn read_on(&mut self, time: Duration) -> Result<bool> {
        let has_news = self.take_answer()?;
        let read = self.read_file(time);
        if let Err(error) = &read {
            self.break_saving(error);
        }
        let is_reading = read?;
        if has_news {
            self.count_again();
        }
        self.send_more();
        Ok(has_news || is_reading)
    }

    fn read_file(&mut self, time: Duration) -> Result<bool> {
        let start = Instant::now();
        loop {
            let has_written = self.write_on();
            match self.reader.session.step() {
                Step::Busy => (),
                Step::Idle if has_written => (),
                Step::Idle => {
                    self.reader.verify()?;
                    return Ok(false);
                }
                Step::Read { from, to, why } => {
                    let read = self.reader.read_piece(from, to, why);
                    if let Err(error) = &read
                        && error.code() == "io_error"
                    {
                        self.reader.session.lose_file(&error.to_string());
                    }
                    read?;
                }
            }
            if self.words.is_none() {
                self.meet()?;
            }
            if start.elapsed() >= time {
                return Ok(true);
            }
        }
    }

    /// Take in the header, once it is there.
    fn meet(&mut self) -> Result<()> {
        let Some(header) = self.reader.session.known_header() else {
            return Ok(());
        };
        let people = Self::find(header, self.ped.as_ref(), &self.base.roles)?;
        let build = Ask::file_build(header, None).ok();
        let is_one_of_many = header.samples().len() > 1;
        let about = build.clone().or(header.other_build().map(str::to_owned));
        let words = Words::new(header, people, build.as_deref());
        self.show_people(words, about);
        let own = self.words.as_ref().and_then(Words::sample);
        if let Some(sample) = own.filter(|_| is_one_of_many) {
            // Start again and keep this person's values, so that a filter needs no second reading.
            self.base.sample = Some(sample.to_owned());
            self.read_again()?;
        }
        Ok(())
    }

    /// Start from the first byte. Notes from another opening of the file are still to be placed.
    fn read_again(&mut self) -> Result<()> {
        let mut session = Self::session(self.size, &self.base)?;
        session.notes.take_from(&self.reader.session.notes);
        *self.reader.session = session;
        Ok(())
    }

    /// The file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the header says. None until it is read.
    pub fn about(&self) -> Option<&VcfAbout> {
        self.about.as_ref()
    }

    /// The PED files in the same folder that say who is whose child in this file, by their names. This
    /// reads each of them. None are found before the header is read.
    pub fn peds(&self) -> Vec<PedFile> {
        let samples = self.reader.session.known_header().map(|h| h.samples());
        let samples = samples.unwrap_or_default();
        let folder = self.path.parent().filter(|_| !samples.is_empty());
        let folder = folder.map(|folder| match folder.as_os_str().is_empty() {
            true => Path::new("."),
            false => folder,
        });
        let Some(Ok(files)) = folder.map(std::fs::read_dir) else {
            return Vec::new();
        };
        let fits = |path: &Path| {
            let ending = path.extension().map(|text| text.to_ascii_lowercase());
            let ending = ending.is_some_and(|text| text == "ped" || text == "fam");
            let is_small = || {
                let about = path.metadata();
                about.is_ok_and(|about| about.is_file() && about.len() <= LARGEST_PED)
            };
            ending && is_small()
        };
        let read = |path: PathBuf| {
            let ped = PedFile::read(path).ok()?;
            ped.ped().has_family(samples).then_some(ped)
        };
        let mut found: Vec<_> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| fits(path))
            .filter_map(read)
            .collect();
        found.sort_by(|one, other| one.path().cmp(other.path()));
        found
    }

    /// The columns of the table, which are those of the website. None before the header is read.
    pub fn columns(&self) -> &[ViewColumn] {
        &self.columns
    }

    /// The sample whose values stand in the table. None if people with a role have columns there,
    /// or if nobody is in the file.
    pub fn sample(&self) -> Option<&str> {
        self.words.as_ref()?.sample()
    }

    /// Up to `count` lines of the table from one on, counting from 0. They are fewer while
    /// [`read_on`](Self::read_on) has yet to fetch the others.
    pub fn rows(&mut self, from: usize, count: usize) -> Vec<ViewRow> {
        self.screen = from..from.saturating_add(count);
        self.reader.session.look(from, count);
        let mut found = Vec::new();
        let rows = self.reader.session.rows_of(from, count);
        let (is_coming, is_asked) = (self.is_coming(), self.is_asked());
        let mut shown = Vec::new();
        for (at, (row, allele, note)) in rows.iter().enumerate() {
            let Some(words) = &self.words else {
                return Vec::new();
            };
            let place = (row.number, *allele);
            if let Some(known) = self.known.get(&place) {
                shown.push(ViewRow {
                    note: (*note).to_owned(),
                    ..known.clone()
                });
                continue;
            }
            let result = self.shown(from + at);
            let looked = result.as_ref().map(|result| self.looked(result));
            let mut one = ViewRow {
                row: row.number,
                alt: row.alleles().nth(*allele).unwrap_or_default().to_owned(),
                note: (*note).to_owned(),
                cells: words.cells(row, *allele, &self.columns, looked),
                state: looked.and_then(|looked| looked.why_not()),
            };
            if looked.is_some_and(|looked| !looked.is_waiting()) {
                found.push((place, one.clone()));
            } else if one.state.is_some() && !is_coming {
                let says = if is_asked { NO_ANSWER } else { NOT_LOOKED_UP };
                one.state = Some(says);
                let columns = self.columns.iter().zip(&mut one.cells);
                for (_, cell) in columns.filter(|(column, _)| column.name == "clinvar") {
                    says.clone_into(cell);
                }
            }
            shown.push(one);
        }
        drop(rows);
        if self.known.len() > KNOWN {
            self.known.clear();
        }
        self.known.extend(found);
        shown
    }

    /// The filter in force, as `hgvs vcf --filter` takes it. Empty if there is none.
    pub fn filter(&self) -> &str {
        self.question.filter.as_deref().unwrap_or_default()
    }

    /// The part of the [`filter`](Self::filter) that somebody typed. The rest was picked beside the
    /// table.
    pub fn typed(&self) -> &str {
        &self.question.view.current.own
    }

    /// The typed filter beside a choice, naming the sample when the view can switch.
    pub fn typed_filter(&self) -> String {
        self.question
            .view
            .current
            .typed_filter()
            .unwrap_or_else(|_| self.typed().to_owned())
    }

    /// Show only what meets this filter, among what was picked. After a mistake the one before stays in force. What needs
    /// a lookup is a mistake unless [`look_up`](Self::look_up) was called.
    pub fn set_filter(&mut self, line: &str) -> std::result::Result<(), FilterError> {
        // A mistake has its place in the line as it was typed.
        let filter = match &self.service {
            Some(_) if line.trim().is_empty() => None,
            Some(_) => Some(read_filter(line)?),
            None => read_without_lookups(line)?,
        };
        if line.trim() == self.typed() {
            return Ok(());
        }
        let mut steps = Vec::new();
        if filter
            .as_ref()
            .is_some_and(|line| line.names(&Column::two_hits))
        {
            // Beside a part, a hit could lose its partner.
            steps.extend(self.unpick());
        }
        let text = line.trim().to_owned();
        steps.push(Action::Type { text });
        self.ask_all(steps).map_err(|error| {
            // It is about people, as in a file without a father.
            let is_personal = |column: Column| {
                column.is_sample() || matches!(column, Column::Of(..) | Column::Family(_))
            };
            let place = filter.and_then(|filter| filter.place(&is_personal));
            let place = place.unwrap_or(0..line.len());
            let count = |text: Option<&str>| text.unwrap_or_default().chars().count();
            FilterError {
                message: error.message,
                position: count(line.get(..place.start)) + 1,
                length: count(line.get(place)),
                suggestion: None,
            }
        })
    }

    /// Each condition of the filter in the words of a viewer.
    pub fn conditions(&self) -> impl Iterator<Item = &str> {
        self.question.conditions.iter().map(|one| one.name.as_str())
    }

    /// Take one of the [`conditions`](Self::conditions) out, counting from 0.
    pub fn remove_condition(&mut self, index: usize) -> Result<()> {
        Ok(self.ask(Action::Remove { index })?)
    }

    /// The filter with brackets that show how it was read, if it mixes `and` and `or` without them.
    pub fn filter_reading(&self) -> Option<&str> {
        self.reader.session.filter_reading()
    }

    /// Sort by the column in this place: first up, then down, and then in the file's order again.
    /// False if a column has no order.
    pub fn sort_by(&mut self, column: usize) -> Result<bool> {
        let Some(line) = self.sort_line(column, false) else {
            return Ok(false);
        };
        let sort = match self.sorted() {
            Some((by, true)) if by == column => String::new(),
            Some((by, false)) if by == column => self.sort_line(column, true).unwrap_or_default(),
            _ => line,
        };
        self.ask(Action::Sort { sort })?;
        Ok(true)
    }

    fn sort_line(&self, column: usize, is_down: bool) -> Option<String> {
        self.columns.get(column)?.sort_line(is_down)
    }

    /// The place of the column that the rows are sorted by, and whether from the highest down.
    /// Until all is read they stand in the file's order.
    pub fn sorted(&self) -> Option<(usize, bool)> {
        self.sorted_by(&self.question.view.current.sort)
    }

    fn sorted_by(&self, sort: &str) -> Option<(usize, bool)> {
        let columns = (0..self.columns.len()).flat_map(|at| [(at, false), (at, true)]);
        let mut columns = columns.filter(|_| !sort.is_empty());
        columns.find(|(at, is_down)| self.sort_line(*at, *is_down).as_deref() == Some(sort))
    }

    /// Ask something else. After a failure the last question goes on.
    fn ask(&mut self, action: Action) -> std::result::Result<(), Fault> {
        self.ask_all([action])
    }

    fn ask_all(
        &mut self,
        actions: impl IntoIterator<Item = Action>,
    ) -> std::result::Result<(), Fault> {
        let mut question = self.question.view.clone().step(Action::Show, None)?;
        for action in actions {
            question = question.view.step(action, None)?;
        }
        self.put(question)
    }

    /// Put a question in force. After a failure the last one goes on.
    fn put(&mut self, question: Change) -> std::result::Result<(), Fault> {
        let ask = self.asked(&question);
        self.reader.session.ask(ask)?;
        self.question = question;
        self.known.clear();
        self.in_sight.clear();
        self.kept.forget_count();
        self.wait_for_yes();
        if let Some(values) = &mut self.values {
            values.is_last = false;
        }
        Ok(())
    }

    /// The whole question, with what every question has in common.
    fn asked(&self, question: &Change) -> Ask {
        let mut ask = self.base.clone();
        ask.filter.clone_from(&question.filter);
        ask.sort = Some(question.view.current.sort.clone());
        ask
    }

    /// What can come next at the end of a filter that somebody types. None after a mistake.
    /// [`read_on`](Self::read_on) counts the values of the file.
    pub fn offers(&mut self, line: &str) -> Option<Offers> {
        let mut typing = Typing::of(line)?;
        if self.service.is_some() {
            typing = typing.with_look_ups();
        }
        let counted = typing.counted();
        let is_there = counted.is_none_or(|field| self.count_values(field, typing.word()));
        let words = self.words.as_ref()?;
        let has_samples = self
            .about
            .as_ref()
            .is_some_and(|one| !one.people.is_empty());
        let field = typing.counted();
        let values = self.values.as_ref();
        let values = values.filter(|values| Some(&values.field) == field.as_ref());
        let choices = values.map(|values| &values.choices);
        Some(Offers {
            is_counting: !is_there,
            ..typing.offers(words.people(), has_samples, choices)
        })
    }

    /// Have the values of a field counted. True if there is nothing more to do for now. Those from
    /// before stay until the new ones are there.
    fn count_values(&mut self, field: String, word: &str) -> bool {
        let known = self.values.as_ref().filter(|known| known.field == field);
        let is_long = known.is_some_and(|known| known.choices.more > 0 || !known.search.is_empty());
        let search = if is_long { word } else { "" };
        // While the file is read, those of its first rows do.
        let is_read = self.reader.session.is_read();
        let is_same = known.is_some_and(|known| known.search == search);
        if is_same && (!is_read || known.is_some_and(|known| known.is_last)) {
            return true;
        }
        let wish = ChoicesWish {
            complete: false,
            field: field.clone(),
            search: Some(search.to_owned()),
            most: None,
        };
        let choices = match self.reader.session.choices(wish) {
            Ok(None) => return false,
            Ok(Some(choices)) => choices,
            // This file can't answer it, and the filter says why.
            Err(_) => Choices::default(),
        };
        self.values = Some(Values {
            field,
            search: search.to_owned(),
            choices,
            is_last: is_read,
        });
        true
    }

    /// The line for a shell that finds the same rows, or why there is none. A command would read a PED
    /// file again, so there is none if that has changed.
    pub fn command(&self) -> Result<String> {
        if self.only_notes() {
            let text = "These are only the rows with a note, and a command can’t ask for them. N shows all rows of the filter, and s saves these.";
            return Err(VcfError::new("usage", text));
        }
        let mut view = self.question.view.clone();
        let state = &mut view.current;
        let path = self.path.to_str().unwrap_or("\0");
        path.trim_start_matches(r"\\?\").clone_into(&mut state.file);
        // Without a question it doesn't matter whose values are read.
        let asks = !self.filter().is_empty() || !state.sort.is_empty();
        state.sample = self.base.sample.clone().filter(|_| asks);
        // What was picked has its words in the filter. Of the people, a command needs only what the
        // header leaves open.
        self.filter().clone_into(&mut state.own);
        (state.part, state.share, state.effect) = (None, None, None);
        (state.people, state.ped) = (Roles::default(), None);
        if asks {
            if let Some(ped) = self.ped.as_ref().filter(|ped| ped.has_changed()) {
                let name = ped.path().file_name().map(Path::new);
                let name = crate::shown_path(name.unwrap_or(ped.path()));
                let why = format!("{name} has changed since, so a command would find other rows.");
                return Err(VcfError::new("file_changed", why));
            }
            let ped = self
                .ped
                .as_ref()
                .map(|ped| ped.path().to_str().unwrap_or("\0"));
            state.ped = ped.map(|ped| ped.trim_start_matches(r"\\?\").to_owned());
            state.people = self.base.roles.clone();
        }
        state.build = self.build.clone().map(Capabilities::of);
        let question = view.step(Action::Show, None)?;
        let command = question.command.filter(|text| !text.contains(is_harmful));
        // While the viewer looks nothing up, neither does the command.
        let end = if self.service.is_none() {
            " --no-lookup"
        } else {
            ""
        };
        command.map(|text| text + end).ok_or_else(|| {
            let hidden =
                "There is no command, because a name in it has signs that no screen shows.";
            VcfError::new("usage", question.no_command.unwrap_or(hidden.to_owned()))
        })
    }

    /// Everything that the file has about one line of the table, counting from 0. None if there is
    /// no such line, or if [`read_on`](Self::read_on) must fetch it first.
    pub fn variant(&mut self, line: usize) -> Option<InFile> {
        let words = self.words.as_ref()?;
        let session = &mut self.reader.session;
        session.look(line, 1);
        let (row, allele, _) = session.rows_of(line, 1).pop()?;
        Some(words.whole(&row, allele, |name| session.filter_meaning(name)))
    }

    /// Continue finding a row, place or gene, using only replies already here.
    pub fn why(
        &self,
        search: &mut crate::vcf::session::Search,
    ) -> Option<crate::vcf::session::Explanation> {
        self.reader.session.why(search)
    }

    /// Express the remaining conditions as the typed filter, including any
    /// that came from the diagrams. The previous selection can restore them.
    pub fn reveal(&mut self, variant: &crate::vcf::session::Variant) -> Result<()> {
        if !variant.hidden_by_notes || variant.conditions.len() > 1 {
            let mut actions = self.unpick();
            actions.push(Action::Type {
                text: variant.remaining.clone(),
            });
            self.ask_all(actions)?;
        }
        if variant.hidden_by_notes {
            self.show_only_notes(false);
        }
        Ok(())
    }

    /// The line of the table where the row with this number starts, or the next that the filter
    /// keeps. None if the reading hasn't come to it.
    pub fn line_of_row(&self, number: usize) -> Result<Option<usize>> {
        Ok(self.reader.session.results_before(number)?)
    }

    /// The line of the table that this alternate of a row has. None if it isn't in the table.
    pub fn line_of(&self, row: usize, alt: &str) -> Option<usize> {
        self.reader.session.line_of(row, alt)
    }

    /// Whether the file was read to its end.
    pub fn is_read(&self) -> bool {
        self.reader.session.is_read()
    }

    /// How far the reading is, and how many lines the table has so far.
    pub fn progress(&self) -> super::VcfProgress {
        let mut progress = self.reader.progress();
        // Include failures of the charts and the rows on screen, even with no filter.
        progress.failed = self.reader.session.failed_lookups().len();
        progress
    }

    /// The lines of the file that couldn't be read as a variant.
    pub fn unreadable(&self) -> &Unreadables {
        self.reader.session.unreadable()
    }
}
