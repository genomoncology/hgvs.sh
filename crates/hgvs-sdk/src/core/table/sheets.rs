//! Which sheet of a workbook is read.

use super::Sheet;

/// What a sheet holds, so that one can be compared with another: whether it is on the right genome
/// build, and then how many DNA changes, places, protein changes, star names and rs numbers it has.
type Rank = (bool, usize, usize, usize, usize, usize, usize);

/// A sheet by its tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    /// Its name.
    pub name: String,
    /// Whether Excel hides it.
    pub is_hidden: bool,
    /// How many of its cells hold a DNA change or place, or protein changes, star names or rs numbers if it has none.
    pub changes: Option<usize>,
}

impl Tab {
    /// A tab that wasn't read yet.
    pub fn new(name: &str, is_hidden: bool) -> Self {
        Self {
            name: name.to_owned(),
            is_hidden,
            changes: None,
        }
    }
}

/// Chooses a sheet: the one that is named, or the visible one with the most DNA changes. One with
/// places on another genome build is taken only if there is no other. `G` is what the caller wants
/// to keep of the one that is taken.
#[derive(Clone, Debug)]
pub struct Sheets<G> {
    tabs: Vec<Tab>,
    wanted: Option<usize>,
    build: String,
    /// The next one to look at.
    at: usize,
    best: Option<(Rank, Chosen<G>)>,
}

/// The sheet that was taken.
#[derive(Clone, Debug)]
pub struct Chosen<G> {
    /// Its number, counted from 0.
    pub at: usize,
    /// Its cells.
    pub sheet: Sheet,
    /// What the caller kept of it.
    pub kept: G,
}

/// The sheet that a person names, by its tab or by its number.
fn named(tabs: &[Tab], wanted: &str) -> Result<usize, String> {
    let wanted = wanted.trim();
    let mut names = tabs.iter().map(|tab| tab.name.trim().to_lowercase());
    let by_name = names.position(|name| name == wanted.to_lowercase());
    let by_number = || {
        let number = wanted.parse::<usize>().ok()?.checked_sub(1)?;
        (number < tabs.len()).then_some(number)
    };
    by_name.or_else(by_number).ok_or_else(|| {
        let names: Vec<_> = tabs.iter().map(|tab| tab.name.as_str()).collect();
        format!(
            "The file has no sheet '{wanted}'. Its sheets are {}.",
            names.join(", ")
        )
    })
}

impl<G> Sheets<G> {
    /// `wanted` is the name or the number of a sheet, and `build` the genome build to read.
    pub fn new(tabs: Vec<Tab>, wanted: Option<&str>, build: &str) -> Result<Self, String> {
        if tabs.is_empty() {
            return Err("The Excel file has no sheet with cells.".to_owned());
        }
        Ok(Self {
            wanted: wanted.map(|wanted| named(&tabs, wanted)).transpose()?,
            build: build.to_owned(),
            at: 0,
            best: None,
            tabs,
        })
    }

    /// The next sheet to read, counted from 0.
    pub fn next_sheet(&mut self) -> Option<usize> {
        while let Some(tab) = self.tabs.get(self.at) {
            let at = self.at;
            self.at += 1;
            if self.wanted.map_or(!tab.is_hidden, |wanted| wanted == at) {
                return Some(at);
            }
        }
        None
    }

    /// Compare a sheet that was read with the best one before it.
    pub fn take(&mut self, at: usize, sheet: Sheet, kept: G) {
        let (changes, places, proteins) = sheet.changes();
        let stars = sheet.star_names();
        let rs = sheet.rs_numbers();
        let addresses = match changes + places + proteins + stars + rs {
            0 => super::columns::address_header(&sheet).map_or(0, |(_, count)| count),
            _ => 0,
        };
        if let Some(tab) = self.tabs.get_mut(at) {
            tab.changes = Some(match changes + places {
                0 if proteins > 0 => proteins,
                0 if stars > 0 => stars,
                0 if rs > 0 => rs,
                0 => addresses,
                count => count,
            });
        }
        let is_fit = changes > 0 || places > 0 && !sheet.is_on_other(&self.build);
        let rank = (is_fit, changes, places, proteins, stars, rs, addresses);
        if self.best.as_ref().is_none_or(|(best, _)| rank > *best) {
            self.best = Some((rank, Chosen { at, sheet, kept }));
        }
    }

    /// Whether naming another sheet can help if one can't be read.
    pub fn is_open(&self) -> bool {
        self.wanted.is_none() && self.tabs.len() > 1
    }

    /// The sheet that was taken, once there is no next one, and all tabs.
    pub fn finish(self) -> Result<(Chosen<G>, Vec<Tab>), String> {
        let what = if self.wanted.is_some() {
            "sheet"
        } else {
            "Excel file"
        };
        let best = self.best.ok_or_else(|| format!("The {what} is empty."))?;
        Ok((best.1, self.tabs))
    }
}
