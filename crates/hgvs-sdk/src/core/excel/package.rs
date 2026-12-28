//! The zip that an Excel file is. Parts that don't change are copied as they are packed.

use super::{super::xlsx::zip, Fault};
use flate2::{Compression, Crc, bufread::DeflateDecoder, write::DeflateEncoder};
use rawzip::{CompressionMethod, ZipArchive};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    ops::Range,
};

/// The most that one part may hold when it is unpacked. The sheet of a file with half a million
/// rows needs about a third of it.
pub(super) const LARGE: u64 = 256 << 20;
/// The same for the parts that list the sheets, the links and the styles.
pub(super) const SMALL: u64 = 32 << 20;
/// The most that all parts may hold together, as the file itself says.
const MAX_TOTAL: u64 = 2 << 30;
/// Names are UTF-8.
const UTF8_NAME: u16 = 1 << 11;

#[derive(Clone, Debug)]
struct Part {
    raw_name: Vec<u8>,
    name: String,
    flags: u16,
    method: CompressionMethod,
    time: [u16; 2],
    crc: u32,
    unpacked: u64,
    packed: Range<usize>,
    attributes: u32,
}

/// The parts of a file, in their order.
#[derive(Clone)]
pub(super) struct Package {
    bytes: Vec<u8>,
    parts: Vec<Part>,
}

impl std::fmt::Debug for Package {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Package")
            .field("bytes", &self.bytes.len())
            .field("parts", &self.parts.len())
            .finish()
    }
}

fn points_outside(name: &str) -> bool {
    let is_up = name.split(['/', '\\']).any(|step| step == "..");
    is_up || name.starts_with(['/', '\\']) || name.get(1..2) == Some(":")
}

fn too_large() -> Fault {
    Fault::new("The Excel file is too large.")
}

impl Package {
    pub(super) fn open(bytes: Vec<u8>) -> Result<Self, Fault> {
        let parts = Self::parts(&bytes)?;
        Ok(Self { bytes, parts })
    }

    fn parts(bytes: &[u8]) -> Result<Vec<Part>, Fault> {
        let broken = |_| Fault::damaged("its list of parts");
        let archive = ZipArchive::from_slice(bytes).map_err(broken)?;
        let mut entries = archive.entries();
        let (mut parts, mut names) = (Vec::new(), BTreeSet::new());
        while let Some(entry) = entries.next_entry().map_err(broken)? {
            let raw_name = entry.file_path().as_bytes().to_vec();
            let name = String::from_utf8_lossy(&raw_name).into_owned();
            if points_outside(&name) {
                return Err(Fault::new(format!(
                    "The Excel file has a part that points outside of the file, '{}'. That's how harmful files are made, so it isn't opened.",
                    name.escape_debug()
                )));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(Fault::new(format!(
                    "The Excel file holds the part '{}' twice, so nobody can tell which counts.",
                    name.escape_debug()
                )));
            }
            if entry.flags().is_encrypted() {
                return Err(Fault::new(
                    "The Excel file has a password. Save it without one.",
                ));
            }
            let data = archive.get_entry(entry.wayfinder()).map_err(broken)?;
            let (start, end) = data.compressed_data_range();
            let place = |at: u64| usize::try_from(at).map_err(|_| too_large());
            let time = entry.last_modified_dos();
            parts.push(Part {
                name,
                flags: entry.flags().bits() & UTF8_NAME,
                method: entry.compression_method(),
                time: [time.packed_time(), time.packed_date()],
                crc: entry.crc32(),
                unpacked: entry.uncompressed_size_hint(),
                packed: place(start)?..place(end)?,
                attributes: entry.external_attributes(),
                raw_name,
            });
        }
        // Parts that share their bytes are small in the file and huge when they are copied.
        let mut places: Vec<_> = parts.iter().map(|part| part.packed.clone()).collect();
        places.sort_by_key(|place| place.start);
        let mut pairs = places.iter().zip(places.iter().skip(1));
        if pairs.any(|(one, next)| next.start < one.end) {
            return Err(Fault::damaged("its list of parts"));
        }
        let sizes = parts.iter().map(|part| part.unpacked);
        if sizes.fold(0, u64::saturating_add) > MAX_TOTAL {
            return Err(Fault::new(
                "The Excel file is too large: it holds more than 2 GB. Save the sheet you need as a file of its own.",
            ));
        }
        Ok(parts)
    }

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    fn find(&self, name: &str) -> Option<&Part> {
        let mut parts = self.parts.iter();
        parts.find(|part| part.name.eq_ignore_ascii_case(name))
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// The text of a part, if there is one. It may hold `most` bytes, and no more than the file
    /// says.
    pub(super) fn text(&self, name: &str, most: u64) -> Result<Option<String>, Fault> {
        let Some(part) = self.find(name) else {
            return Ok(None);
        };
        let packed = self.bytes.get(part.packed.clone()).unwrap_or_default();
        let mut text = Vec::new();
        if part.unpacked > most {
            return Err(Fault::new(format!(
                "The Excel file is too large: {name} holds more than {} MB. Save the sheet you need as a file of its own.",
                most >> 20
            )));
        }
        let limit = part.unpacked + 1;
        let read = match part.method {
            CompressionMethod::STORE => packed.take(limit).read_to_end(&mut text),
            CompressionMethod::DEFLATE => DeflateDecoder::new(packed)
                .take(limit)
                .read_to_end(&mut text),
            _ => return Err(Fault::damaged(name)),
        };
        let mut crc = Crc::new();
        crc.update(&text);
        if read.is_err() || text.len() as u64 != part.unpacked || crc.sum() != part.crc {
            return Err(Fault::damaged(name));
        }
        String::from_utf8(text)
            .map(Some)
            .map_err(|_| Fault::damaged(name))
    }

    /// The same file with another text in one part.
    pub(super) fn with(&self, name: &str, text: &str) -> Result<Vec<u8>, Fault> {
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::default());
        let packed = packer
            .write_all(text.as_bytes())
            .and_then(|()| packer.finish());
        let packed = packed.map_err(|_| too_large())?;
        let mut crc = Crc::new();
        crc.update(text.as_bytes());
        let mut out = Vec::with_capacity(self.bytes.len() + packed.len());
        let mut list = zip::Directory::default();
        for part in &self.parts {
            let is_new = part.name.eq_ignore_ascii_case(name);
            let (data, method, crc, unpacked) = if is_new {
                (packed.as_slice(), 8, crc.sum(), text.len() as u64)
            } else {
                let data = self.bytes.get(part.packed.clone()).unwrap_or_default();
                (data, part.method.as_u16(), part.crc, part.unpacked)
            };
            let entry = zip::Part {
                name: &part.raw_name,
                flags: part.flags,
                method,
                time: part.time,
                crc,
                packed: data.len() as u64,
                unpacked,
                attributes: part.attributes,
            };
            list.add(&entry, out.len() as u64)
                .map_err(|_| too_large())?;
            entry.begin(&mut out).map_err(|_| too_large())?;
            out.extend(data);
        }
        let start = out.len() as u64;
        list.finish(&mut out, start).map_err(|_| too_large())?;
        Ok(out)
    }
}
