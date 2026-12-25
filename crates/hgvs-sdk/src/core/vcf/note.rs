//! A person's own notes on the alleles of a file, in a field of its INFO column.

use super::annotated::percent_encode_vcf;

const NAME: &str = "HGVS_my_note";
const MEANING: &str = "A person's own note on this allele, percent-encoded";

/// The column of a table with these notes.
pub const NOTE_COLUMN: &str = "hgvs_my_note";

/// The field that holds the notes. Other programs drop its line from the header or write their own,
/// and the notes have to outlive that. So a field of our name is ours, unless the header says that
/// it holds something else than text. Then ours has the next number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteField {
    number: usize,
    key: String,
    /// What the header says about the fields of our name.
    described: Vec<Described>,
    /// The line of ours, if there is one.
    own: Option<Described>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Described {
    /// In the name `HGVS_my_note_2` it is 2, and without one it is 1.
    number: usize,
    is_text: bool,
    is_for_each_allele: bool,
    has_our_words: bool,
}

impl Default for NoteField {
    fn default() -> Self {
        Self {
            number: 1,
            key: NAME.to_owned(),
            described: Vec::new(),
            own: None,
        }
    }
}

fn number_of(name: &str) -> Option<usize> {
    match name.strip_prefix(NAME)? {
        "" => Some(1),
        rest => rest.strip_prefix('_')?.parse().ok(),
    }
}

impl NoteField {
    /// Whether the header says that the file has notes.
    pub fn is_declared(&self) -> bool {
        self.own.is_some()
    }

    /// Take what the header says about an INFO field.
    pub(super) fn declare(&mut self, fields: &[(&str, &str)]) {
        let value = |wanted| fields.iter().find(|(key, _)| *key == wanted);
        let value = |wanted| value(wanted).map_or("", |(_, value)| *value);
        let Some(number) = number_of(value("ID")) else {
            return;
        };
        self.described.push(Described {
            number,
            is_text: value("Type") == "String",
            is_for_each_allele: value("Number") == "A",
            has_our_words: value("Description") == MEANING,
        });
        let texts = || self.described.iter().filter(|it| it.is_text).copied();
        // We take a number only when those before it belong to somebody else.
        let own = texts().find(|it| it.has_our_words && it.is_for_each_allele);
        self.own = own.or_else(|| texts().max_by_key(|it| it.number));
        let is_free = |number: &usize| self.described.iter().all(|it| it.number != *number);
        let free = (1..).find(is_free).unwrap_or(1);
        self.name(self.own.map_or(free, |own| own.number));
    }

    fn name(&mut self, number: usize) {
        self.number = number;
        self.key = match number {
            1 => NAME.to_owned(),
            _ => format!("{NAME}_{number}"),
        };
    }

    /// Whether a row may have notes. It is quick, for every row of a long file.
    pub fn may_be_in(line: &str) -> bool {
        line.contains(NAME)
    }

    /// Look at a row of a file whose header doesn't say which field is ours. A higher number than
    /// the ones so far is, because we take one only when those before it belong to somebody else.
    /// True means that what was read before were no notes.
    pub fn see(&mut self, info: &str) -> bool {
        if self.is_declared() {
            return false;
        }
        let names = info.split(';').map(name_of);
        let last = names.filter_map(number_of).max();
        let last = last.filter(|number| *number > self.number);
        last.inspect(|number| self.name(*number)).is_some()
    }

    /// Whether the line of the header doesn't fit what a note for each allele needs, as after a
    /// program that described the field by itself.
    pub(super) fn is_misdescribed(&self, id: &str) -> bool {
        id == self.key && self.own.is_some_and(|own| !own.is_for_each_allele)
    }

    /// The line for the header.
    pub fn header_line(&self) -> String {
        let key = &self.key;
        format!("##INFO=<ID={key},Number=A,Type=String,Description=\"{MEANING}\">")
    }

    fn is(&self, entry: &str) -> bool {
        name_of(entry) == self.key
    }

    fn value<'a>(&self, info: &'a str) -> Option<&'a str> {
        let entry = info.split(';').find(|entry| self.is(entry))?;
        Some(entry.split_once('=').map_or("", |(_, value)| value))
    }

    /// What the field holds for each of a row's `count` alleles. If somebody typed a comma, the
    /// last allele has the rest.
    fn values<'a>(&self, info: &'a str, count: usize) -> Vec<&'a str> {
        let value = self.value(info).unwrap_or_default();
        let mut values: Vec<_> = value.splitn(count, ',').collect();
        values.resize(count, ".");
        values
    }

    /// The note on each of a row's `count` alleles, empty where there is none.
    pub fn read(&self, info: &str, count: usize) -> Vec<String> {
        self.values(info, count).into_iter().map(decoded).collect()
    }

    /// The INFO column with these notes in it, one for each allele, and all else as it was. An
    /// allele without a new note keeps what it had.
    pub fn write(&self, info: &str, new: &[Option<&str>]) -> String {
        let mut values = Vec::new();
        for (old, new) in self.values(info, new.len()).into_iter().zip(new) {
            values.push(match new {
                None if old.is_empty() => ".".to_owned(),
                None => old.to_owned(),
                Some("") => ".".to_owned(),
                Some(note) => encoded(note),
            });
        }
        let has_any = values.iter().any(|value| value != ".");
        let entry = has_any.then(|| format!("{}={}", self.key, values.join(",")));
        let mut entry = entry.as_deref();
        let mut entries = Vec::new();
        for old in info.split(';').filter(|old| !matches!(*old, "" | ".")) {
            if self.is(old) {
                entries.extend(entry.take());
            } else {
                entries.push(old);
            }
        }
        entries.extend(entry);
        if entries.is_empty() {
            return ".".to_owned();
        }
        entries.join(";")
    }
}

fn name_of(entry: &str) -> &str {
    entry.split_once('=').map_or(entry, |(name, _)| name)
}

/// What a person typed, as a note.
pub fn as_note(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.replace(is_hazard, "");
    text.trim().to_owned()
}

/// A sign that does something to a terminal and says nothing to a reader.
fn is_hazard(sign: char) -> bool {
    sign.is_control() && !matches!(sign, '\n' | '\r' | '\t')
}

fn encoded(note: &str) -> String {
    if note == "." {
        return "%2E".to_owned();
    }
    let mut out = String::new();
    percent_encode_vcf(note, &mut out);
    out
}

/// The text of a value. One that wasn't encoded as ours are is the text itself.
fn decoded(value: &str) -> String {
    if value == "." {
        return String::new();
    }
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('%') {
        bytes.extend_from_slice(before.as_bytes());
        let code = after.get(..2).filter(|code| !code.starts_with('+'));
        if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            bytes.push(byte);
            rest = after.get(2..).unwrap_or_default();
        } else {
            bytes.push(b'%');
            rest = after;
        }
    }
    bytes.extend_from_slice(rest.as_bytes());
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains(is_hazard) => text,
        _ => value.to_owned(),
    }
}
