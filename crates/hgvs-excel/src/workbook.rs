//! The sheets of a file, and what all of them share.

use super::{
    Fault,
    date::Shown,
    package::{LARGE, Package, SMALL},
    sheet::{self, Grid, MAX_CELLS, is_off_line},
    write,
    xml::{attribute, entity, walk},
};
use quick_xml::events::Event;
use std::collections::{BTreeMap, BTreeSet};

const OLD: &str = "This is an old Excel file (.xls). Open it in Excel and save it as .xlsx.";
const PASSWORD: &str =
    "The Excel file has a password. Open it in Excel, save it without one, and give that file.";
const BINARY: &str = "This is a binary Excel file (.xlsb). Open it in Excel and save it as .xlsx.";
const OPEN_DOCUMENT: &str = "This is an OpenDocument file. Save it as .xlsx.";
const WORD: &str = "This is a Word document. Copy its table into a sheet, and save that as .xlsx.";
const NOT_EXCEL: &str = "This isn't an Excel file.";
const TYPES: &str = "[Content_Types].xml";

/// A sheet as its tab shows it.
#[derive(Clone, Debug)]
pub struct SheetName {
    /// The name on the tab.
    pub name: String,
    /// Whether the tab is hidden.
    pub hidden: bool,
    part: String,
}

/// An Excel file, opened but not changed.
#[derive(Clone)]
pub struct Workbook {
    package: Package,
    sheets: Vec<SheetName>,
    strings: Vec<String>,
    /// Which of the shared texts have raised or lowered letters.
    raised_strings: BTreeSet<usize>,
    /// Which cell styles raise or lower the whole text.
    raised_styles: BTreeSet<usize>,
    /// What the format of each cell style shows.
    formats: Vec<Shown>,
    from_1904: bool,
    ending: &'static str,
}

impl std::fmt::Debug for Workbook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workbook")
            .field("sheets", &self.sheets.len())
            .field("strings", &self.strings.len())
            .field("formats", &self.formats.len())
            .field("from_1904", &self.from_1904)
            .field("ending", &self.ending)
            .finish_non_exhaustive()
    }
}

struct Link {
    id: String,
    kind: String,
    part: String,
}

/// The links of a part to others in the file. One that leads out of it is only an error if it is
/// needed, so it gets an empty name.
fn links(package: &Package, of: &str) -> Result<Vec<Link>, Fault> {
    let (folder, file) = of.rsplit_once('/').unwrap_or(("", of));
    let lead = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let name = format!("{lead}_rels/{file}.rels");
    let Some(text) = package.text(&name, SMALL)? else {
        return Ok(Vec::new());
    };
    let mut links = Vec::new();
    walk(&text, &name, |event, _| {
        let (Event::Start(element) | Event::Empty(element)) = event else {
            return Ok(());
        };
        if element.local_name().as_ref() != "Relationship" {
            return Ok(());
        }
        let read = |name| attribute(element, name).unwrap_or_default();
        let is_outside = read("TargetMode") == "External";
        let part = resolve(folder, &read("Target")).filter(|_| !is_outside);
        links.push(Link {
            id: read("Id"),
            kind: read("Type")
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned(),
            part: part.unwrap_or_default(),
        });
        Ok(())
    })?;
    Ok(links)
}

/// The name of a part that a link in `folder` leads to, if it is in the file.
fn resolve(folder: &str, target: &str) -> Option<String> {
    let mut steps: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => folder.split('/').filter(|step| !step.is_empty()).collect(),
    };
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                steps.pop()?;
            }
            _ => steps.push(step),
        }
    }
    Some(steps.join("/"))
}

/// The most texts that cells can share.
const MAX_STRINGS: usize = 5_000_000;

fn add(all: &mut Vec<String>) -> Result<(), Fault> {
    if all.len() >= MAX_STRINGS {
        return Err(Fault::new(
            "The Excel file holds more than 5,000,000 texts. Save the sheet you need as a file of its own.",
        ));
    }
    all.push(String::new());
    Ok(())
}

/// The texts that cells share, and which of them have raised or lowered letters. A sound that is
/// written beside a Japanese one is left out.
fn read_strings(text: &str, part: &str) -> Result<(Vec<String>, BTreeSet<usize>), Fault> {
    let (mut all, mut raised): (Vec<String>, _) = (Vec::new(), BTreeSet::new());
    let (mut in_text, mut in_sound) = (false, false);
    walk(text, part, |event, _| {
        if let Event::Start(element) | Event::Empty(element) = event
            && element.local_name().as_ref() == "vertAlign"
            && is_off_line(element)
        {
            raised.insert(all.len().saturating_sub(1));
        }
        match event {
            Event::Start(element) => match element.local_name().as_ref() {
                "si" => add(&mut all)?,
                "t" => in_text = !in_sound,
                "rPh" => in_sound = true,
                _ => {}
            },
            Event::Empty(element) if element.local_name().as_ref() == "si" => add(&mut all)?,
            Event::End(element) => match element.local_name().as_ref() {
                "si" => {
                    if let Some(last) = all.last_mut() {
                        *last = plain(last);
                    }
                }
                "t" => in_text = false,
                "rPh" => in_sound = false,
                _ => {}
            },
            _ if in_text => {
                if let Some(last) = all.last_mut() {
                    add_text(last, event, part)?;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok((all, raised))
}

/// Add what a piece of XML says to a text.
pub(super) fn add_text(text: &mut String, event: &Event<'_>, part: &str) -> Result<(), Fault> {
    match event {
        Event::Text(more) => text.push_str(more),
        Event::CData(more) => text.push_str(more),
        Event::GeneralRef(name) => {
            text.push(entity(name).ok_or_else(|| Fault::damaged(part))?);
        }
        _ => {}
    }
    Ok(())
}

/// The code in front of a text that begins with one such as `_x000D_`, in Excel's own spelling.
pub(super) fn code(text: &str) -> Option<u32> {
    let hex = text.strip_prefix("_x")?;
    if hex.get(4..5) != Some("_") {
        return None;
    }
    u32::from_str_radix(hex.get(..4)?, 16).ok()
}

/// A text with signs in place of Excel's codes for them.
pub(super) fn plain(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find("_x") {
        let (before, coded) = rest.split_at(at);
        out.push_str(before);
        let sign = code(coded).and_then(char::from_u32);
        out.push(sign.unwrap_or('_'));
        rest = coded
            .get(if sign.is_some() { 7 } else { 1 }..)
            .unwrap_or_default();
    }
    out + rest
}

/// What the number format of each cell style shows, and which styles raise or lower the text.
fn read_formats(text: &str, part: &str) -> Result<(Vec<Shown>, BTreeSet<usize>), Fault> {
    let (mut own, mut formats) = (BTreeMap::new(), Vec::new());
    let (mut fonts, mut raised_fonts, mut raised) = (0_usize, BTreeSet::new(), BTreeSet::new());
    let (mut in_fonts, mut in_cells) = (false, false);
    walk(text, part, |event, _| {
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let id = attribute(element, "numFmtId").and_then(|id| id.parse::<u32>().ok());
                match element.local_name().as_ref() {
                    "fonts" => in_fonts = matches!(event, Event::Start(_)),
                    "font" if in_fonts => fonts += 1,
                    "vertAlign" if in_fonts && is_off_line(element) => {
                        raised_fonts.insert(fonts);
                    }
                    "cellXfs" => in_cells = true,
                    "numFmt" => {
                        let code = attribute(element, "formatCode").unwrap_or_default();
                        own.insert(id.unwrap_or_default(), Shown::of(&code));
                    }
                    "xf" if in_cells => {
                        let id = id.unwrap_or_default();
                        let font = attribute(element, "fontId").unwrap_or_default();
                        if raised_fonts.contains(&font.parse().unwrap_or(0_usize).saturating_add(1))
                        {
                            raised.insert(formats.len());
                        }
                        let format = own.get(&id).copied();
                        formats.push(format.unwrap_or_else(|| Shown::built_in(id)));
                    }
                    _ => {}
                }
            }
            Event::End(element) => match element.local_name().as_ref() {
                "fonts" => in_fonts = false,
                "cellXfs" => in_cells = false,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    })?;
    Ok((formats, raised))
}

/// The kind of file by its first bytes and its parts, if it isn't an Excel file that we read.
fn other_kind(package: &Package) -> Option<&'static str> {
    if package.has("xl/workbook.bin") {
        Some(BINARY)
    } else if package.has("word/document.xml") {
        Some(WORD)
    } else if package.has(TYPES) {
        None
    } else if package.has("mimetype") {
        Some(OPEN_DOCUMENT)
    } else {
        Some(NOT_EXCEL)
    }
}

/// How the name of a file with these content types ends.
fn ending(types: &str) -> &'static str {
    let has = |kind: &str| types.contains(kind);
    if has("sheet.macroEnabled.main+xml") {
        "xlsm"
    } else if has("template.macroEnabled.main+xml") {
        "xltm"
    } else if has("spreadsheetml.template.main+xml") {
        "xltx"
    } else {
        "xlsx"
    }
}

impl Workbook {
    /// Whether the bytes begin as an Excel file does, a new one or an old one.
    pub fn is_one(bytes: &[u8]) -> bool {
        bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"\xd0\xcf\x11\xe0")
    }

    /// Open a file. Only the list of its sheets and what they share is read.
    pub fn open(bytes: Vec<u8>) -> Result<Self, Fault> {
        if bytes.starts_with(b"\xd0\xcf\x11\xe0") {
            // A file with a password is the same kind of container as an old file.
            let name: Vec<u8> = "EncryptedPackage"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            let is_locked = bytes.windows(name.len()).any(|part| part == name);
            return Err(Fault::new(if is_locked { PASSWORD } else { OLD }));
        }
        let package = Package::open(bytes)?;
        if let Some(message) = other_kind(&package) {
            return Err(Fault::new(message));
        }
        let types = package.text(TYPES, SMALL)?.unwrap_or_default();
        let start = links(&package, "")?;
        let book = start.into_iter().find(|link| link.kind == "officeDocument");
        let book = book.map_or_else(|| "xl/workbook.xml".to_owned(), |link| link.part);
        let text = package
            .text(&book, SMALL)?
            .ok_or_else(|| Fault::new(NOT_EXCEL))?;
        let links = links(&package, &book)?;
        let shared = |kind: &str| links.iter().find(|link| link.kind == kind);
        let shared = |kind: &str, most| -> Result<Option<(String, &str)>, Fault> {
            let Some(link) = shared(kind) else {
                return Ok(None);
            };
            Ok(package
                .text(&link.part, most)?
                .map(|text| (text, link.part.as_str())))
        };
        let strings = shared("sharedStrings", LARGE)?;
        let strings = strings
            .map(|(text, part)| read_strings(&text, part))
            .transpose()?;
        let formats = shared("styles", SMALL)?;
        let formats = formats
            .map(|(text, part)| read_formats(&text, part))
            .transpose()?;
        let (strings, raised_strings) = strings.unwrap_or_default();
        let (formats, raised_styles) = formats.unwrap_or_default();
        let (mut sheets, mut from_1904) = (Vec::new(), false);
        let by_id: BTreeMap<_, _> = links.iter().map(|link| (link.id.as_str(), link)).collect();
        let mut taken = BTreeSet::new();
        walk(&text, &book, |event, _| {
            let (Event::Start(element) | Event::Empty(element)) = event else {
                return Ok(());
            };
            match element.local_name().as_ref() {
                "workbookPr" => {
                    let set = attribute(element, "date1904");
                    from_1904 = matches!(set.as_deref(), Some("1" | "true"));
                }
                "sheet" => {
                    let id = attribute(element, "id").unwrap_or_default();
                    // A chart can have a tab of its own, and it has no cells.
                    let link = by_id.get(id.as_str());
                    if let Some(link) = link.filter(|link| link.kind == "worksheet") {
                        if !link.part.is_empty() && !taken.insert(link.part.as_str()) {
                            return Err(Fault::damaged("its list of sheets"));
                        }
                        sheets.push(SheetName {
                            name: attribute(element, "name").unwrap_or_default(),
                            hidden: attribute(element, "state")
                                .is_some_and(|state| state != "visible"),
                            part: link.part.clone(),
                        });
                    }
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            package,
            sheets,
            strings,
            raised_strings,
            raised_styles,
            formats,
            from_1904,
            ending: ending(&types),
        })
    }

    /// The sheets in the order of their tabs.
    pub fn sheets(&self) -> &[SheetName] {
        &self.sheets
    }

    /// How the name of the file has to end, so that Excel opens it.
    pub fn ending(&self) -> &'static str {
        self.ending
    }

    /// Where the file keeps a sheet.
    fn part(&self, sheet: usize) -> Result<&str, Fault> {
        let sheet = self
            .sheets
            .get(sheet)
            .ok_or_else(|| Fault::new("The file has no such sheet."))?;
        if sheet.part.is_empty() {
            return Err(Fault::new(format!(
                "The sheet '{}' is outside of the file, and links are never followed.",
                sheet.name
            )));
        }
        Ok(&sheet.part)
    }

    fn xml(&self, sheet: usize) -> Result<(String, &str), Fault> {
        let part = self.part(sheet)?;
        let text = self.package.text(part, LARGE)?;
        Ok((text.ok_or_else(|| Fault::damaged(part))?, part))
    }

    /// Read the cells of a sheet, counted from 0.
    pub fn read(&self, sheet: usize) -> Result<Grid, Fault> {
        let (text, part) = self.xml(sheet)?;
        let shared = |value: &str| value.trim().parse::<usize>().ok();
        let is_raised = |kind: &str, style: usize, value: &str| {
            let is_shared = kind == "s" && !self.raised_strings.is_empty();
            self.raised_styles.contains(&style)
                || is_shared && shared(value).is_some_and(|at| self.raised_strings.contains(&at))
        };
        let value = |kind: &str, style: usize, value: &str| match kind {
            "s" => shared(value).and_then(|at| self.strings.get(at)).cloned(),
            "b" => Some(if value.trim() == "1" { "TRUE" } else { "FALSE" }.to_owned()),
            "" | "n" => {
                let format = self.formats.get(style).copied().unwrap_or(Shown::General);
                Some(format.text(value, self.from_1904))
            }
            // A day, or a day and a time.
            "d" => Some(value.trim_end_matches("T00:00:00").replacen('T', " ", 1)),
            _ => Some(plain(value)),
        };
        sheet::read(&text, part, value, is_raised)
    }

    /// Whether `count` new cells fit behind the table in each of these rows. What the cells hold
    /// isn't known yet, so their size is what they mostly need.
    pub fn check_room(
        &self,
        sheet: usize,
        grid: &Grid,
        rows: &BTreeSet<usize>,
        count: usize,
    ) -> Result<(), Fault> {
        /// How long the XML of one of our cells is, as measured in papers whose tables
        /// are nearly full.
        const CELL: usize = 60;
        let top = rows.first().copied().unwrap_or_default();
        let first = grid.free_column(top);
        write::check_columns(first + count)?;
        let more = rows.iter().map(|row| {
            let width = grid.rows.get(*row).map_or(0, Vec::len);
            first + count - width.min(first)
        });
        if grid.held + more.sum::<usize>() > MAX_CELLS {
            return Err(Fault::new(
                "With the new columns the sheet would have more than 5,000,000 cells.",
            ));
        }
        let (text, _) = self.xml(sheet)?;
        if (text.len() + rows.len() * count * CELL) as u64 > LARGE {
            return Err(Fault::new(
                "With the new columns the sheet would hold more than 256 MB.",
            ));
        }
        Ok(())
    }

    /// The same file with these cells behind the table, and how many rows its sheet then has: one
    /// list for each row of the sheet, from its first row on, and the headings in the row `header`.
    /// The columns in `numbers` hold numbers where their text is one. Everything else is text.
    ///
    /// The new file is read again. It is given back only if every cell that was there still reads
    /// as before and every new one as it should.
    pub fn with_columns(
        &self,
        sheet: usize,
        grid: &Grid,
        header: usize,
        cells: &[Vec<String>],
        numbers: &[usize],
    ) -> Result<(Vec<u8>, usize), Fault> {
        let mut making = Making::new(sheet, header);
        loop {
            if let Some(made) = making.step(self, grid, cells, numbers)? {
                return Ok(made);
            }
        }
    }
}

/// How far a new file is.
enum Part {
    /// Nothing is there yet.
    Begun,
    /// The XML of the sheet with the new cells.
    Written(String),
    /// The new file, to be read again.
    Packed(Box<Workbook>),
    /// The new file and what its sheet holds.
    Read(Box<Workbook>, Grid),
}

/// Makes a new file in parts, as `Workbook::with_columns` does at once.
pub struct Making {
    sheet: usize,
    header: usize,
    part: Part,
}

impl std::fmt::Debug for Making {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stage = match self.part {
            Part::Begun => "begun",
            Part::Written(_) => "written",
            Part::Packed(_) => "packed",
            Part::Read(_, _) => "read",
        };
        f.debug_struct("Making")
            .field("sheet", &self.sheet)
            .field("header", &self.header)
            .field("stage", &stage)
            .finish()
    }
}

impl Making {
    /// Begin with a sheet that has its headings in the row `header`.
    pub fn new(sheet: usize, header: usize) -> Self {
        Self {
            sheet,
            header,
            part: Part::Begun,
        }
    }

    /// Do the next part. Returns the new file with the rows of its sheet once it is made. The
    /// arguments are the same each time.
    pub fn step(
        &mut self,
        workbook: &Workbook,
        grid: &Grid,
        cells: &[Vec<String>],
        numbers: &[usize],
    ) -> Result<Option<(Vec<u8>, usize)>, Fault> {
        // Rows above the headings can get cells too.
        let top = cells.iter().position(|row| !row.is_empty());
        let first = grid.free_column(top.map_or(self.header, |top| top.min(self.header)));
        self.part = match std::mem::replace(&mut self.part, Part::Begun) {
            Part::Begun => {
                let (text, part) = workbook.xml(self.sheet)?;
                let ours = write::Ours {
                    first,
                    header: self.header,
                    cells,
                    numbers,
                    formats: &workbook.formats,
                };
                Part::Written(ours.put_into(&text, part)?)
            }
            Part::Written(text) => {
                let part = workbook.part(self.sheet)?;
                let bytes = workbook.package.with(part, &text)?;
                Part::Packed(Box::new(Workbook::open(bytes)?))
            }
            Part::Packed(made) => {
                let again = made.read(self.sheet)?;
                Part::Read(made, again)
            }
            Part::Read(made, again) => {
                check(grid, &again, first, cells)?;
                return Ok(Some((made.package.into_bytes(), again.rows.len())));
            }
        };
        Ok(None)
    }
}

/// Whether the new sheet holds every cell that was there, and every new one as it should.
fn check(grid: &Grid, again: &Grid, first: usize, cells: &[Vec<String>]) -> Result<(), Fault> {
    let cell = |rows: &[Vec<String>], row: usize, at: usize| {
        let row = rows.get(row).and_then(|row| row.get(at));
        row.cloned().unwrap_or_default()
    };
    let rows = again.rows.len().max(grid.rows.len()).max(cells.len());
    let is_same = (0..rows).all(|row| {
        let width = again.rows.get(row).map_or(0, Vec::len);
        let width = width.max(first + cells.get(row).map_or(0, Vec::len));
        (0..width).all(|column| {
            let expected = match column.checked_sub(first) {
                Some(at) => write::shortened(&cell(cells, row, at)),
                None => cell(&grid.rows, row, column),
            };
            cell(&again.rows, row, column) == expected
        })
    });
    if is_same {
        return Ok(());
    }
    Err(Fault::new(
        "The finished Excel file doesn't read as it should, so it wasn't written. Save the sheet as CSV UTF-8, and give that file.",
    ))
}
