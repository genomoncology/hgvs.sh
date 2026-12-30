//! Small workbooks for the tests, and the parts of a finished one.

use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};
use std::io::{Read, Write};

/// A file in a zip: its name and its bytes.
pub(crate) type Part = (String, Vec<u8>);

fn part(name: &str, text: &str) -> Part {
    (name.to_owned(), text.as_bytes().to_vec())
}

/// The parts of a workbook with these sheets, each by its name and what stands in `<worksheet>`.
pub(crate) fn parts(sheets: &[(&str, &str)], strings: &str, settings: &str) -> Vec<Part> {
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let package = "http://schemas.openxmlformats.org/package/2006";
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let (mut types, mut names, mut links) = (String::new(), String::new(), String::new());
    let mut made = Vec::new();
    for (at, (name, inside)) in sheets.iter().enumerate() {
        let at = at + 1;
        types += &format!(
            "<Override PartName=\"/xl/worksheets/sheet{at}.xml\" ContentType=\"{kind}.worksheet+xml\"/>"
        );
        names += &format!("<sheet name=\"{name}\" sheetId=\"{at}\" r:id=\"rId{at}\"/>");
        links += &format!(
            "<Relationship Id=\"rId{at}\" Type=\"{office}/worksheet\" Target=\"worksheets/sheet{at}.xml\"/>"
        );
        made.push(part(&format!("xl/worksheets/sheet{at}.xml"), &format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<worksheet xmlns=\"{main}\">{inside}</worksheet>")));
    }
    for (at, file) in ["styles", "sharedStrings"].iter().enumerate() {
        types +=
            &format!("<Override PartName=\"/xl/{file}.xml\" ContentType=\"{kind}.{file}+xml\"/>");
        links += &format!(
            "<Relationship Id=\"rId9{at}\" Type=\"{office}/{file}\" Target=\"{file}.xml\"/>"
        );
    }
    // Style 1 is a day and a month, 2 a whole date, and 3 a month and a year.
    let formats = "<fonts count=\"1\"><font/></fonts><fills count=\"1\"><fill/></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs>";
    let mut all = vec![
        part(
            "[Content_Types].xml",
            &format!(
                "<Types xmlns=\"{package}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{kind}.sheet.main+xml\"/>{types}</Types>"
            ),
        ),
        part(
            "_rels/.rels",
            &format!(
                "<Relationships xmlns=\"{package}/relationships\"><Relationship Id=\"rId1\" Type=\"{office}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        part(
            "xl/workbook.xml",
            &format!(
                "<workbook xmlns=\"{main}\" xmlns:r=\"{office}\">{settings}<sheets>{names}</sheets></workbook>"
            ),
        ),
        part(
            "xl/_rels/workbook.xml.rels",
            &format!("<Relationships xmlns=\"{package}/relationships\">{links}</Relationships>"),
        ),
        part(
            "xl/styles.xml",
            &format!(
                "<styleSheet xmlns=\"{main}\"><numFmts count=\"1\"><numFmt numFmtId=\"164\" formatCode=\"[$-409]d\\-mmm;@\"/></numFmts>{formats}<cellXfs count=\"4\"><xf/><xf numFmtId=\"164\"/><xf numFmtId=\"14\"/><xf numFmtId=\"17\"/></cellXfs></styleSheet>"
            ),
        ),
        part(
            "xl/sharedStrings.xml",
            &format!("<sst xmlns=\"{main}\">{strings}</sst>"),
        ),
    ];
    all.append(&mut made);
    all
}

/// Rows of texts from A1 on, as Excel writes them.
pub(crate) fn rows(rows: &[&[&str]]) -> String {
    let mut all = String::new();
    for (at, row) in rows.iter().enumerate() {
        all += &format!("<row r=\"{}\">", at + 1);
        for (letter, text) in ('A'..).zip(*row) {
            if !text.is_empty() {
                let text = text.replace('&', "&amp;").replace('<', "&lt;");
                all += &format!(
                    "<c r=\"{letter}{}\" t=\"inlineStr\"><is><t>{text}</t></is></c>",
                    at + 1
                );
            }
        }
        all += "</row>";
    }
    format!("<sheetData>{all}</sheetData>")
}

/// A workbook with one sheet.
pub(crate) fn simple(inside: &str) -> Vec<u8> {
    zipped(&parts(&[("Sheet1", inside)], "", ""))
}

/// The parts as a zip.
pub(crate) fn zipped(parts: &[Part]) -> Vec<u8> {
    let (mut all, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in parts {
        let mut crc = Crc::new();
        crc.update(bytes);
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::fast());
        packer.write_all(bytes).unwrap();
        let packed = packer.finish().unwrap();
        let size = |bytes: &[u8]| u32::try_from(bytes.len()).unwrap().to_le_bytes();
        let name_size = u16::try_from(name.len()).unwrap().to_le_bytes();
        let shared = [
            &[20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0][..],
            &crc.sum().to_le_bytes(),
            &size(&packed),
            &size(bytes),
            &name_size,
            &[0, 0],
        ]
        .concat();
        let start = size(&all);
        list.extend(
            [
                &b"PK\x01\x02\x14\0"[..],
                &shared,
                &[0; 10],
                &start,
                name.as_bytes(),
            ]
            .concat(),
        );
        all.extend([&b"PK\x03\x04"[..], &shared, name.as_bytes(), &packed].concat());
    }
    let count = u16::try_from(parts.len()).unwrap().to_le_bytes();
    let (size, start) = (
        u32::try_from(list.len()).unwrap(),
        u32::try_from(all.len()).unwrap(),
    );
    all.extend(&list);
    all.extend(
        [
            &b"PK\x05\x06\0\0\0\0"[..],
            &count,
            &count,
            &size.to_le_bytes(),
            &start.to_le_bytes(),
            &[0, 0],
        ]
        .concat(),
    );
    all
}

/// The parts of a zip in their order.
pub(crate) fn unzipped(bytes: &[u8]) -> Vec<Part> {
    let archive = rawzip::ZipArchive::from_slice(bytes).unwrap();
    let mut entries = archive.entries();
    let mut all = Vec::new();
    while let Some(entry) = entries.next_entry().unwrap() {
        let name = String::from_utf8(entry.file_path().as_bytes().to_vec()).unwrap();
        let data = archive.get_entry(entry.wayfinder()).unwrap();
        let mut bytes = Vec::new();
        if entry.compression_method() == rawzip::CompressionMethod::DEFLATE {
            data.verifying_reader(DeflateDecoder::new(data.data()))
                .read_to_end(&mut bytes)
                .unwrap();
        } else {
            data.verifying_reader(data.data())
                .read_to_end(&mut bytes)
                .unwrap();
        }
        all.push((name, bytes));
    }
    all
}

/// The text of a part.
pub(crate) fn text_of(parts: &[Part], name: &str) -> String {
    let found = parts.iter().find(|(part, _)| part == name);
    String::from_utf8(found.unwrap_or_else(|| panic!("no {name}")).1.clone()).unwrap()
}

/// Each cell of a sheet's XML: its place, its whole element, and its text if the sheet itself has it.
pub(crate) fn cells(xml: &str) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for start in xml.match_indices("<c r=\"").map(|(at, _)| at) {
        let rest = &xml[start..];
        let head = rest.find('>').unwrap();
        let end = if rest[..head].ends_with('/') {
            head + 1
        } else {
            rest.find("</c>").unwrap() + 4
        };
        let element = &rest[..end];
        let place = element.split('"').nth(1).unwrap().to_owned();
        let inside = |open: &str, close: &str| {
            let text = element.split(open).nth(1)?;
            Some(text.split(close).next()?.to_owned())
        };
        let text = inside("<t>", "</t>")
            .or_else(|| inside("<v>", "</v>"))
            .unwrap_or_default();
        let text = text
            .replace("&gt;", ">")
            .replace("&lt;", "<")
            .replace("&amp;", "&");
        found.push((place, element.to_owned(), text));
    }
    found
}
