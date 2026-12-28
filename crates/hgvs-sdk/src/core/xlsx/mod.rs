//! One new sheet, independent of the optional reader for existing workbooks.
pub(super) mod zip;

/// The longest text that Excel takes in a cell.
pub(super) const MAX_CELL: usize = 32_767;

/// The letters of a column that is counted from 0, as Excel shows them.
pub(super) fn letters(column: usize) -> String {
    let mut left = column + 1;
    let mut letters = Vec::new();
    while left > 0 {
        let letter = u8::try_from((left - 1) % 26).unwrap_or_default();
        letters.push(char::from(b'A' + letter));
        left = (left - 1) / 26;
    }
    letters.iter().rev().collect()
}

/// The code in front of a text that begins with one such as `_x000D_`, in Excel's own spelling.
pub(super) fn code(text: &str) -> Option<u32> {
    let hex = text.strip_prefix("_x")?;
    if hex.get(4..5) != Some("_") {
        return None;
    }
    u32::from_str_radix(hex.get(..4)?, 16).ok()
}

/// Text for XML. Signs that XML doesn't allow are left out.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(sign),
            _ if sign.is_control() || matches!(sign, '\u{fffe}' | '\u{ffff}') => {}
            _ => out.push(sign),
        }
    }
    out
}

/// A text as Excel takes it. A code such as `_x000D_` that is meant as it stands gets one itself.
pub(super) fn cell_text(text: &str) -> String {
    let mut out = String::new();
    for (at, sign) in text.char_indices() {
        let rest = text.get(at..).unwrap_or_default();
        if sign == '_' && code(rest).is_some() {
            out.push_str("_x005F");
        }
        out.push(sign);
    }
    escaped(&out)
}

use flate2::{Compression, Crc, CrcWriter, write::DeflateEncoder};
use std::io::{self, Write};

const PARTS: [(&str, &str); 4] = [
    (
        "[Content_Types].xml",
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
    ),
    (
        "_rels/.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    ),
    (
        "xl/workbook.xml",
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Variants" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
    ),
    (
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
    ),
];

const START: &[u8] =
    br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#;
const END: &[u8] = b"</sheetData></worksheet>";
const DATA_ROWS: usize = 1_048_575;

/// A workbook limit, distinct from failure to write to the destination.
#[derive(Debug)]
pub(crate) struct Limit(String);

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Limit {}

fn limit(message: impl Into<String>) -> io::Error {
    io::Error::other(Limit(message.into()))
}

pub(crate) fn check_rows(count: usize) -> io::Result<()> {
    if count > DATA_ROWS {
        return Err(limit(format!(
            "At least {count} data rows. Excel holds {DATA_ROWS} plus the header. Save as TSV instead."
        )));
    }
    Ok(())
}

// Excel retains 15 significant decimal digits and has no subnormal numbers.
// Count the original digits, before parsing can round them away.
fn fits(text: &str) -> bool {
    let Some(value) = super::filter::number(text) else {
        return false;
    };
    let mantissa = text.split(['e', 'E']).next().unwrap_or_default();
    let digits = mantissa.trim_start_matches(['+', '-']).replace('.', "");
    let significant = digits.trim_start_matches('0');
    significant.is_empty()
        || (significant.len() <= 15 && value.is_normal() && value.abs() <= 9.99999999999999e307)
}

/// Only the ZIP directory, the compressor and the current output chunk stay in memory.
#[derive(Debug)]
pub(crate) struct Book {
    directory: zip::Directory,
    sheet: zip::Part<'static>,
    start: u64,
    data_start: u64,
    xml: CrcWriter<DeflateEncoder<Vec<u8>>>,
    row: usize,
}

impl Book {
    pub(crate) fn new() -> io::Result<Self> {
        let mut directory = zip::Directory::default();
        let mut out = Vec::new();
        let time = [0, 33]; // First DOS date, 1980-01-01.
        for (name, text) in PARTS {
            let mut crc = Crc::new();
            crc.update(text.as_bytes());
            let part = zip::Part {
                name: name.as_bytes(),
                time,
                crc: crc.sum(),
                packed: text.len() as u64,
                unpacked: text.len() as u64,
                ..Default::default()
            };
            directory.add(&part, out.len() as u64)?;
            part.begin(&mut out)?;
            out.extend(text.as_bytes());
        }
        let sheet = zip::Part {
            name: b"xl/worksheets/sheet1.xml",
            time,
            method: 8,
            flags: 8,
            ..Default::default()
        };
        let start = out.len() as u64;
        sheet.begin(&mut out)?;
        let data_start = out.len() as u64;
        let mut xml = CrcWriter::new(DeflateEncoder::new(out, Compression::fast()));
        xml.write_all(START)?;
        Ok(Self {
            directory,
            sheet,
            start,
            data_start,
            xml,
            row: 0,
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.row == 0
    }

    /// Consume complete saved records. A saved cell cannot contain tabs or line breaks.
    pub(crate) fn write(&mut self, table: &str, numeric: &[bool]) -> io::Result<()> {
        let mut xml = String::new();
        for line in table.lines() {
            check_rows(self.row)?;
            self.row += 1;
            let row = self.row;
            xml.clear();
            xml.push_str(&format!(r#"<row r="{row}">"#));
            for (index, text) in line.split('\t').enumerate() {
                let col = letters(index);
                xml.push_str(&format!(r#"<c r="{col}{row}""#));
                if row > 1 && numeric.get(index) == Some(&true) && fits(text) {
                    xml.push_str(&format!(" t=\"n\"><v>{text}</v></c>"));
                } else {
                    if text.encode_utf16().count() > MAX_CELL
                        || text.contains(['\u{fffe}', '\u{ffff}'])
                    {
                        return Err(limit(format!(
                            "Excel cannot hold cell {col}{row} unchanged. Save as TSV instead."
                        )));
                    }
                    xml.push_str(r#" t="inlineStr"><is><t xml:space="preserve">"#);
                    xml.push_str(&cell_text(text));
                    xml.push_str("</t></is></c>");
                }
            }
            xml.push_str("</row>");
            self.xml.write_all(xml.as_bytes())?;
        }
        Ok(())
    }

    pub(crate) fn ready(&mut self) -> &mut Vec<u8> {
        self.xml.get_mut().get_mut()
    }

    pub(crate) fn finish(mut self) -> io::Result<Vec<u8>> {
        self.xml.write_all(END)?;
        self.sheet.crc = self.xml.crc().sum();
        let mut encoder = self.xml.into_inner();
        encoder.try_finish()?;
        self.sheet.packed = encoder.total_out();
        self.sheet.unpacked = encoder.total_in();
        let mut out = encoder.finish()?;
        let before = out.len();
        self.sheet.descriptor(&mut out)?;
        let directory_start = self.data_start + self.sheet.packed + (out.len() - before) as u64;
        self.directory.add(&self.sheet, self.start)?;
        self.directory.finish(&mut out, directory_start)?;
        Ok(out)
    }
}
