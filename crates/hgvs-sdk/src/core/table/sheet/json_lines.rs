//! Treat object keys as a heading row. Retain the byte offset of each closing brace so
//! unknown fields, nested values, spelling of numbers and line endings survive the round trip.
use super::{BOM, Line, Sheet};
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};

struct Object<'a> {
    headings: &'a mut Vec<String>,
    columns: &'a mut BTreeMap<String, usize>,
}

impl<'de> Visitor<'de> for Object<'_> {
    type Value = Vec<String>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("one object per line")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut cells = Vec::new();
        let mut seen = BTreeSet::new();
        while let Some((key, raw)) = map.next_entry::<String, &RawValue>()? {
            let column = *self.columns.entry(key.clone()).or_insert_with(|| {
                let next = self.headings.len();
                self.headings.push(key);
                next
            });
            if !seen.insert(column) {
                return Err(serde::de::Error::custom("duplicate column"));
            }
            // A nested object or list is never a source of variant names.
            let text = match raw.get().as_bytes().first() {
                Some(b'"') => serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)?,
                Some(b'{' | b'[' | b'n') | None => String::new(),
                _ => raw.get().to_owned(),
            };
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            if let Some(cell) = cells.get_mut(column) {
                *cell = text;
            }
        }
        Ok(cells)
    }
}

impl Sheet {
    /// The first logical row holds the keys. Line one is therefore row two.
    pub(super) fn json_lines(bytes: Vec<u8>) -> Result<Self, String> {
        let mut headings = Vec::new();
        let mut columns = BTreeMap::new();
        let mut rows = Vec::new();
        let input = bytes.strip_prefix(BOM).unwrap_or(&bytes);
        let mut start = bytes.len() - input.len();
        for (i, line) in input.split_inclusive(|b| *b == b'\n').enumerate() {
            let mut reader = serde_json::Deserializer::from_slice(line);
            let object = Object {
                headings: &mut headings,
                columns: &mut columns,
            };
            let cells = reader
                .deserialize_map(object)
                .and_then(|cells| reader.end().map(|()| cells))
                .map_err(|error| {
                    let detail = error.to_string();
                    let what = if detail.starts_with("duplicate column") {
                        "a duplicate key"
                    } else if line.iter().all(u8::is_ascii_whitespace) {
                        "a blank line"
                    } else if error.is_eof() {
                        "an unfinished object"
                    } else {
                        "invalid JSON or a value that isn't an object"
                    };
                    format!("JSON Lines, line {} has {what}. Write one object per line with each key only once.", i + 1)
                })?;
            let end = line.iter().rposition(|b| *b == b'}').unwrap_or_default();
            rows.push(Line {
                body: start..start + end,
                cells,
                facts: Vec::new(),
            });
            start += line.len();
        }
        rows.insert(
            0,
            Line {
                body: 0..0,
                cells: headings,
                facts: Vec::new(),
            },
        );
        Self {
            bytes,
            delimiter: 0,
            is_utf8: true,
            name: String::new(),
            raised: BTreeSet::new(),
            rows,
            looked: 0,
        }
        .filled()
        .map_err(str::to_owned)
    }

    pub(super) fn append_fields(&self, columns: &[Vec<String>]) -> (Vec<u8>, usize) {
        let mut out = Vec::with_capacity(self.bytes.len());
        let mut at = 0;
        let headings = columns.first().into_iter().flatten();
        for (row, values) in self.rows.iter().zip(columns).skip(1) {
            out.extend_from_slice(self.bytes.get(at..row.body.end).unwrap_or_default());
            at = row.body.end;
            let mut comma = !row.cells.is_empty();
            for (key, value) in headings.clone().zip(values) {
                if comma {
                    out.push(b',');
                }
                comma = true;
                // Both are strings, so serialization to a byte vector is infallible.
                let _ = serde_json::to_writer(&mut out, key);
                out.push(b':');
                let _ = serde_json::to_writer(&mut out, value);
            }
        }
        out.extend_from_slice(self.bytes.get(at..).unwrap_or_default());
        (out, self.rows.len())
    }
}
