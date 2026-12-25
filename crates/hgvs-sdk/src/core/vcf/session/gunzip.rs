//! Unzips a file that arrives in pieces, and remembers where in it one can start to unzip.
//!
//! A gzip file may have many members, one after the other. A VCF that was made for tools that look
//! rows up has one for every 64 KB, so that any row can be read without the rest. An ordinary one
//! has a single member, and is unzipped from its start.

use flate2::write::GzDecoder;
use std::io::Write;

const MAGIC: [u8; 2] = [0x1f, 0x8b];
/// Members that start closer together than this share a mark.
const APART: u64 = 1 << 15;

/// A place where one can start to unzip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    /// The byte of the file.
    pub(super) zipped: u64,
    /// The byte of the text.
    pub(super) text: u64,
}

/// Whether a file that starts with these bytes is zipped.
pub(super) fn is_zipped(start: &[u8]) -> bool {
    start.starts_with(&MAGIC)
}

/// Unzips from a [`Mark`] on.
#[derive(Debug)]
pub(super) struct Gunzip {
    member: Option<GzDecoder<Vec<u8>>>,
    at: Mark,
    marks: Vec<Mark>,
}

impl Gunzip {
    pub(super) fn new(from: Mark) -> Self {
        Self {
            member: None,
            at: from,
            marks: Vec::new(),
        }
    }

    /// The places found so far.
    pub(super) fn take_marks(&mut self) -> Vec<Mark> {
        std::mem::take(&mut self.marks)
    }

    /// Unzip the next bytes of the file, and add the text to `out`.
    pub(super) fn feed(&mut self, mut bytes: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        while !bytes.is_empty() {
            if self.member.is_none() {
                self.mark();
            }
            let member = self
                .member
                .get_or_insert_with(|| GzDecoder::new(Vec::new()));
            let taken = member.write(bytes).map_err(|error| damaged(&error))?;
            self.at.zipped += taken as u64;
            bytes = bytes.get(taken..).unwrap_or_default();
            let text = member.get_mut();
            self.at.text += text.len() as u64;
            out.append(text);
            if taken == 0 {
                self.end_member(out)?;
            }
        }
        Ok(())
    }

    /// The file has no more bytes.
    pub(super) fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        self.end_member(out)
    }

    fn end_member(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        let Some(member) = self.member.take() else {
            return Ok(());
        };
        let mut text = member.finish().map_err(|error| damaged(&error))?;
        self.at.text += text.len() as u64;
        out.append(&mut text);
        Ok(())
    }

    fn mark(&mut self) {
        let far = |last: &Mark| self.at.text >= last.text + APART;
        if self.marks.last().is_none_or(far) {
            self.marks.push(self.at);
        }
    }
}

fn damaged(error: &std::io::Error) -> String {
    format!(
        "The compressed data is damaged or cut short: {error}. Copy or download the file again."
    )
}

#[cfg(test)]
mod tests {
    use super::{Gunzip, Mark};
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    fn member(text: &[u8]) -> Vec<u8> {
        let mut zip = GzEncoder::new(Vec::new(), Compression::default());
        zip.write_all(text).unwrap();
        zip.finish().unwrap()
    }

    fn unzip(file: &[u8], from: Mark, piece: usize) -> Result<(Vec<u8>, Vec<Mark>), String> {
        let (mut gunzip, mut text) = (Gunzip::new(from), Vec::new());
        for bytes in file[from.zipped as usize..].chunks(piece) {
            gunzip.feed(bytes, &mut text)?;
        }
        gunzip.finish(&mut text)?;
        Ok((text, gunzip.take_marks()))
    }

    #[test]
    fn reads_every_member_in_pieces_of_any_size() {
        let texts: Vec<Vec<u8>> = (0..5u8).map(|i| vec![b'a' + i; 50_000]).collect();
        // Tools end such a file with an empty member.
        let file: Vec<u8> = texts
            .iter()
            .map(Vec::as_slice)
            .chain([&[][..]])
            .flat_map(member)
            .collect();
        let whole = texts.concat();
        for piece in [1, 7, 100, 1 << 16] {
            let (text, marks) = unzip(&file, Mark { zipped: 0, text: 0 }, piece).unwrap();
            assert!(text == whole, "pieces of {piece}");
            assert_eq!(marks.len(), 6, "one mark for each member");
            for mark in marks {
                let (rest, _) = unzip(&file, mark, piece).unwrap();
                assert!(rest == whole[mark.text as usize..], "from {mark:?}");
            }
        }
    }

    /// Every cut and every damaged byte of a small file with three members and an empty last one.
    #[test]
    fn says_when_the_file_is_cut_short_or_damaged() {
        let start = Mark { zipped: 0, text: 0 };
        let texts: [&[u8]; 4] = [
            b"##fileformat=VCFv4.2\n#CHROM",
            &[b'x'; 300],
            b"chr1\t5\n",
            b"",
        ];
        let members = texts.map(member);
        let ends: Vec<usize> = (1..=4)
            .map(|count| members[..count].concat().len())
            .collect();
        let (file, whole) = (members.concat(), texts.concat());
        let is_told = |result: Result<_, String>| {
            result.is_err_and(|error| error.contains("damaged or cut short"))
        };
        for end in 1..file.len() {
            // A cut between two members leaves a file that is whole as far as anyone can tell.
            let expected = !ends.contains(&end);
            assert_eq!(
                is_told(unzip(&file[..end], start, 64)),
                expected,
                "cut at {end}"
            );
        }
        for at in 0..file.len() {
            let mut wrong = file.clone();
            wrong[at] ^= 1;
            let result = unzip(&wrong, start, 64);
            // A header also has a time and the name of a system, which change nothing.
            let same = result.as_ref().is_ok_and(|(text, _)| *text == whole);
            assert!(same || is_told(result), "damaged at {at}");
        }
        let trailing = [file.as_slice(), b"not gzip"].concat();
        assert!(is_told(unzip(&trailing, start, 64)), "text after the end");
    }

    #[test]
    fn notices_a_long_file_that_ends_early_or_has_a_wrong_checksum() {
        let start = Mark { zipped: 0, text: 0 };
        // Text that doesn't zip well, so that the data has many blocks.
        let text: Vec<u8> = (0..200_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let mut file = member(&text);
        assert!(
            unzip(&file[..file.len() / 2], start, 1 << 16).is_err(),
            "cut in the middle"
        );
        let sum = file.len() - 6;
        file[sum] ^= 1;
        assert!(unzip(&file, start, 1 << 16).is_err(), "a wrong checksum");
    }
}
