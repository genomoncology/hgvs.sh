//! `hgvs vcf --sort`: its line, and the finished lines that wait in memory for their order.

use super::filter::{refuse, wants_lookup};
use hgvs_sh::vcf::{SortKey, SortOrder};
use std::{io, process::ExitCode};

/// Read the line before anything else happens, so that a wrong one costs nothing.
pub(super) fn read(line: &str, json: bool) -> Result<SortOrder, ExitCode> {
    SortOrder::parse(line).map_err(|error| refuse("invalid_sort", line, &error, json))
}

/// Why the order can't do without a lookup, if it can't.
pub(super) fn needs_lookup(order: &SortOrder) -> Option<String> {
    wants_lookup("sort", &|column| order.names(&|named| named == column))
}

/// The lines of the output, each with its place.
pub(super) struct Sorter {
    order: SortOrder,
    sample: Option<usize>,
    /// What the current row writes, and at the end the header.
    row: Vec<u8>,
    lines: Vec<(SortKey, Box<[u8]>)>,
}

impl Sorter {
    pub(super) fn new(order: SortOrder, sample: Option<usize>) -> Self {
        Self {
            order,
            sample,
            row: Vec::new(),
            lines: Vec::new(),
        }
    }

    pub(super) fn order(&self) -> &SortOrder {
        &self.order
    }

    pub(super) fn sample(&self) -> Option<usize> {
        self.sample
    }

    pub(super) fn write(&mut self, bytes: &[u8]) {
        self.row.extend_from_slice(bytes);
    }

    /// The row is written. Its lines have these places.
    pub(super) fn end_row(&mut self, keys: Vec<SortKey>) -> io::Result<()> {
        let mut keys = keys.into_iter();
        for line in self.row.split_inclusive(|byte| *byte == b'\n') {
            let key = keys
                .next()
                .ok_or_else(|| io::Error::other("a line has no place in the order"))?;
            self.lines.push((key, line.into()));
        }
        self.row.clear();
        Ok(())
    }

    /// Write the header, which was handed over after the last row, and the sorted lines, until
    /// `is_stopped`. Returns how many lines were written, and of how many.
    pub(super) fn finish(
        mut self,
        is_stopped: impl Fn() -> bool,
        mut write: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(usize, usize)> {
        // Equal lines stay in the file's order.
        self.lines
            .sort_by(|one, other| self.order.compare(&one.0, &other.0));
        let total = self.lines.len();
        // Sorting millions of lines takes seconds. A stop in that time leaves no header.
        if is_stopped() {
            return Ok((0, total));
        }
        write(&self.row)?;
        for (done, (_, line)) in self.lines.iter().enumerate() {
            if done > 0 && is_stopped() {
                return Ok((done, total));
            }
            write(line)?;
        }
        Ok((total, total))
    }
}

#[test]
fn a_stop_while_writing_says_how_far_it_came() {
    use std::cell::RefCell;
    let sorter = || {
        let order = SortOrder::parse("position desc").unwrap();
        let mut sorter = Sorter::new(order, None);
        for number in 1..=3 {
            let line = format!("chr1\t{number}\t.\tG\tA\t.\t.\t.");
            let row = hgvs_sh::vcf::Row::parse(&line, number).unwrap();
            let key = sorter.order().key(&row, 0, None, None, None);
            sorter.write(format!("{number}\n").as_bytes());
            sorter.end_row(vec![key]).unwrap();
        }
        sorter.write(b"#\n");
        sorter
    };
    // Stopped before the first line, it writes no header either.
    for (stop_after, expected) in [(0, ""), (2, "#\n3\n2\n"), (9, "#\n3\n2\n1\n")] {
        let written = RefCell::new(Vec::<u8>::new());
        let lines = || {
            let text = written.borrow();
            text.iter()
                .filter(|byte| **byte == b'\n')
                .count()
                .saturating_sub(1)
        };
        let counts = sorter()
            .finish(
                || lines() >= stop_after,
                |line| {
                    written.borrow_mut().extend_from_slice(line);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(counts, (stop_after.min(3), 3));
        assert_eq!(written.borrow().as_slice(), expected.as_bytes());
    }
}
