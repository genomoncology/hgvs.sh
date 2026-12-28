//! Writes block gzip (BGZF), which `tabix` and `bcftools` can jump around in and every gzip reader
//! can unpack. The format is in the SAM specification, section 4.1.

use flate2::{Compress, Compression, Crc, FlushCompress, Status};
use std::io::{self, Write};

/// The most text in one block, as in the format's own tools.
const TEXT: usize = 0xff00;
/// The most that a block can hold beside its header and trailer.
const PACKED: usize = 0x1_0000 - 18 - 8;
/// An empty block, which says that the file is whole.
const END: [u8; 28] = [
    0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 0xff, 6, 0, b'B', b'C', 2, 0, 27, 0, 3, 0, 0, 0, 0, 0, 0, 0,
    0, 0,
];

pub(super) struct BlockGzip<W> {
    out: W,
    text: Vec<u8>,
    packed: Vec<u8>,
    deflate: Compress,
}

impl<W: Write> BlockGzip<W> {
    pub(super) fn new(out: W) -> Self {
        Self {
            out,
            text: Vec::with_capacity(TEXT),
            packed: Vec::with_capacity(PACKED),
            deflate: Compress::new(Compression::default(), false),
        }
    }

    pub(super) fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let room = (TEXT - self.text.len()).min(bytes.len());
            let (now, later) = bytes.split_at(room);
            self.text.extend_from_slice(now);
            bytes = later;
            if self.text.len() == TEXT {
                self.write_block()?;
            }
        }
        Ok(())
    }

    /// Write what is left, and the block that ends the file.
    pub(super) fn finish(mut self) -> io::Result<W> {
        if !self.text.is_empty() {
            self.write_block()?;
        }
        self.out.write_all(&END)?;
        Ok(self.out)
    }

    fn write_block(&mut self) -> io::Result<()> {
        self.packed.clear();
        self.deflate.reset();
        let status =
            self.deflate
                .compress_vec(&self.text, &mut self.packed, FlushCompress::Finish)?;
        let length = short(self.text.len())?;
        if status != Status::StreamEnd || self.packed.len() > PACKED {
            // It doesn't shrink, so it goes in as it is.
            self.packed.clear();
            self.packed.push(1);
            self.packed.extend_from_slice(&length.to_le_bytes());
            self.packed.extend_from_slice(&(!length).to_le_bytes());
            self.packed.extend_from_slice(&self.text);
        }
        let mut crc = Crc::new();
        crc.update(&self.text);
        // The header holds the length of the whole block, less one.
        let size = short(self.packed.len() + 18 + 8 - 1)?;
        self.out.write_all(&[
            0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 0xff, 6, 0, b'B', b'C', 2, 0,
        ])?;
        self.out.write_all(&size.to_le_bytes())?;
        self.out.write_all(&self.packed)?;
        self.out.write_all(&crc.sum().to_le_bytes())?;
        self.out.write_all(&u32::from(length).to_le_bytes())?;
        self.text.clear();
        Ok(())
    }
}

fn short(length: usize) -> io::Result<u16> {
    u16::try_from(length).map_err(io::Error::other)
}

#[test]
fn any_text_comes_back_whole() {
    use std::io::Read;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut noise = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    };
    let noise: Vec<u8> = (0..40_000).flat_map(|_| noise()).collect();
    let mut plain = noise.clone();
    plain.fill(b'A');
    for text in [&noise, &plain] {
        for length in [0, 1, TEXT - 1, TEXT, TEXT + 1, 3 * TEXT, text.len()] {
            for piece in [997, TEXT, text.len()] {
                let mut zipped = BlockGzip::new(Vec::new());
                for bytes in text[..length].chunks(piece) {
                    zipped.write_all(bytes).unwrap();
                }
                let zipped = zipped.finish().unwrap();
                let mut back = Vec::new();
                flate2::read::MultiGzDecoder::new(&zipped[..])
                    .read_to_end(&mut back)
                    .unwrap();
                assert!(
                    back == text[..length],
                    "{length} bytes in pieces of {piece}"
                );
            }
        }
    }
}
