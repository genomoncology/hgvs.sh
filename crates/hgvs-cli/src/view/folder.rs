//! What a folder holds that the viewer can open. It only reads, and opens a file only for its header.

use super::line::Line;
use super::table::is_table;
use hgvs_sh::{VcfView, shown_path};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The folder that holds this one.
    Above,
    Folder,
    /// A VCF.
    File,
    Table,
}

#[derive(Debug)]
pub(super) struct Entry {
    pub(super) kind: Kind,
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) changed: Option<SystemTime>,
}

/// What the header of the marked file says.
#[derive(Debug)]
pub(super) enum About {
    Reading(Box<VcfView>),
    Known(Box<VcfView>, Vec<String>),
    Fault(String),
}

#[derive(Debug)]
pub(super) struct Folder {
    pub(super) path: PathBuf,
    pub(super) entries: Vec<Entry>,
    /// How many files it holds that the viewer can't open.
    pub(super) others: usize,
    pub(super) fault: Option<String>,
    /// Only the names with these letters are listed.
    pub(super) narrow: Line,
    pub(super) is_typing: bool,
    pub(super) cursor: super::Cursor,
    /// The marked file and its header.
    pub(super) about: Option<(PathBuf, About)>,
}

fn is_vcf(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".vcf", ".vcf.gz", ".vcf.bgz"]
        .iter()
        .any(|ending| name.ends_with(ending))
}

fn read(folder: &Path) -> io::Result<(Vec<Entry>, usize)> {
    let (mut found, mut others) = (Vec::new(), 0);
    for file in fs::read_dir(folder)? {
        let file = file?;
        let name = shown_path(Path::new(&file.file_name()));
        // This follows a link to what it stands for. One that leads nowhere counts as another file.
        let about = fs::metadata(file.path());
        let kind = match &about {
            Ok(about) if about.is_dir() => Kind::Folder,
            Ok(about) if about.is_file() && is_vcf(&name) => Kind::File,
            Ok(about) if about.is_file() && is_table(&name) => Kind::Table,
            _ => {
                others += 1;
                continue;
            }
        };
        if kind == Kind::Folder && name.starts_with('.') {
            continue;
        }
        found.push(Entry {
            size: about.as_ref().map_or(0, fs::Metadata::len),
            changed: about.and_then(|about| about.modified()).ok(),
            path: file.path(),
            kind,
            name,
        });
    }
    found.sort_by_cached_key(|entry| {
        let name = entry.name.to_lowercase();
        (entry.kind != Kind::Folder, name, entry.name.clone())
    });
    Ok((found, others))
}

impl Folder {
    /// List the folder, with this file or folder marked, or else the first one in it.
    pub(super) fn open(path: PathBuf, marked: Option<&Path>) -> Self {
        let mut folder = Self {
            path,
            entries: Vec::new(),
            others: 0,
            fault: None,
            narrow: Line::default(),
            is_typing: false,
            cursor: super::Cursor::default(),
            about: None,
        };
        folder.list(marked);
        folder
    }

    fn list(&mut self, marked: Option<&Path>) {
        self.entries.clear();
        if let Some(above) = self.path.parent() {
            self.entries.push(Entry {
                kind: Kind::Above,
                path: above.to_owned(),
                name: "..".to_owned(),
                size: 0,
                changed: None,
            });
        }
        match read(&self.path) {
            Ok((found, others)) => {
                self.entries.extend(found);
                (self.others, self.fault) = (others, None);
            }
            Err(error) => self.fault = Some(format!("This folder can't be read: {error}.")),
        }
        let listed = self.listed();
        let first = usize::from(listed.len() > 1 && self.narrow.text.is_empty());
        let place = marked.and_then(|path| listed.iter().position(|entry| entry.path == path));
        self.cursor.mark = place.unwrap_or(first);
    }

    /// Somebody comes back, and the folder may have changed since.
    pub(super) fn refresh(&mut self) {
        let marked = self.marked().map(|entry| entry.path.clone());
        self.list(marked.as_deref());
    }

    /// List every name again, with the same one marked.
    pub(super) fn widen(&mut self) {
        let marked = self.marked().map(|entry| entry.path.clone());
        self.is_typing = false;
        self.narrow = Line::default();
        self.list(marked.as_deref());
    }

    pub(super) fn listed(&self) -> Vec<&Entry> {
        let letters = self.narrow.text.to_lowercase();
        let has = |entry: &&Entry| {
            letters.is_empty()
                || entry.kind != Kind::Above && entry.name.to_lowercase().contains(&letters)
        };
        self.entries.iter().filter(has).collect()
    }

    pub(super) fn marked(&self) -> Option<&Entry> {
        self.listed().get(self.cursor.mark).copied()
    }

    /// Read the header of the marked file. True if there is more to do.
    pub(super) fn work(&mut self, time: Duration) -> bool {
        let marked = self.marked().filter(|entry| entry.kind == Kind::File);
        let marked = marked.map(|entry| entry.path.clone());
        let Some(path) = marked else {
            self.about = None;
            return false;
        };
        let about = match self.about.take() {
            Some((of, about)) if of == path => about,
            _ => match VcfView::open(&path) {
                Ok(view) => About::Reading(Box::new(view)),
                Err(error) => About::Fault(error.to_string()),
            },
        };
        let about = match about {
            About::Reading(mut view) => match view.read_on(time) {
                Err(error) if view.about().is_none() => About::Fault(error.to_string()),
                _ if view.about().is_some() => {
                    let peds = view.peds();
                    let peds = peds.iter().filter_map(|ped| ped.path().file_name());
                    let peds = peds
                        .map(|name| name.to_string_lossy().into_owned())
                        .collect();
                    About::Known(view, peds)
                }
                _ => About::Reading(view),
            },
            known => known,
        };
        let is_reading = matches!(about, About::Reading(_));
        self.about = Some((path, about));
        is_reading
    }
}

/// A size as people read it.
pub(super) fn size(bytes: u64) -> String {
    let units = ["KB", "MB", "GB", "TB", "PB", "EB"];
    let mut unit = 1000;
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    for name in units {
        let rounded = |parts: u128| (u128::from(bytes) * parts + unit / 2) / unit;
        let (whole, tenths) = (rounded(1), rounded(10));
        if tenths < 100 {
            return format!("{}.{} {name}", tenths / 10, tenths % 10);
        }
        // What rounds to 1,000 of a unit is one of the next.
        if whole < 1000 {
            return format!("{whole} {name}");
        }
        unit *= 1000;
    }
    String::new()
}

/// A time as "2026-12-24 09:12", in UTC. Nothing here knows the local time zone.
pub(super) fn date(time: SystemTime) -> String {
    let Ok(since) = time.duration_since(SystemTime::UNIX_EPOCH) else {
        return String::new();
    };
    let (minutes, days) = (since.as_secs() / 60 % 1440, since.as_secs() / 86_400);
    // Days since March 1 of the year 0, in eras of 400 years: a leap day is then a year's last.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = match month {
        0..=9 => (era * 400 + year, month + 3),
        _ => (era * 400 + year + 1, month - 9),
    };
    let (hour, minute) = (minutes / 60, minutes % 60);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
}
