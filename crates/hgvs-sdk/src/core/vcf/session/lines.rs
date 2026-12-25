//! Cuts text that arrives in pieces into lines.

use super::super::MAX_LINE_BYTES;

/// Holds the start of a line until its end arrives.
#[derive(Debug, Default)]
pub(super) struct Lines {
    partial: Vec<u8>,
    /// How long the line is so far, which may be more than is held.
    length: u64,
}

impl Lines {
    /// Pass each whole line to `found`, with its line ending and its length in the text.
    pub(super) fn feed(&mut self, mut text: &[u8], mut found: impl FnMut(&[u8], u64)) {
        while let Some(end) = memchr::memchr(b'\n', text) {
            let (line, rest) = text.split_at(end + 1);
            if self.partial.is_empty() {
                found(line, line.len() as u64);
            } else {
                self.add(line);
                self.finish(&mut found);
            }
            text = rest;
        }
        self.add(text);
    }

    /// Pass the last line, if it has no line ending.
    pub(super) fn finish(&mut self, mut found: impl FnMut(&[u8], u64)) {
        if !self.partial.is_empty() {
            found(&self.partial, self.length);
            self.partial.clear();
            self.length = 0;
        }
    }

    /// Nobody can read a line over the limit, so there is no need to hold more of it than shows
    /// that it is one.
    fn add(&mut self, text: &[u8]) {
        let room = (MAX_LINE_BYTES + 3).saturating_sub(self.partial.len());
        self.partial
            .extend_from_slice(text.get(..room).unwrap_or(text));
        self.length += text.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::Lines;

    #[test]
    fn finds_the_same_lines_in_pieces_of_any_size() {
        let text = b"one\n\ntwo\r\nthree\nlast";
        let whole: Vec<_> = text.split_inclusive(|byte| *byte == b'\n').collect();
        for piece in 1..=text.len() {
            let (mut lines, mut found) = (Lines::default(), Vec::new());
            let mut keep = |line: &[u8], length| {
                assert_eq!(line.len() as u64, length, "pieces of {piece}");
                found.push(line.to_vec());
            };
            for bytes in text.chunks(piece) {
                lines.feed(bytes, &mut keep);
            }
            lines.finish(&mut keep);
            assert_eq!(found, whole, "pieces of {piece}");
        }
    }
}
