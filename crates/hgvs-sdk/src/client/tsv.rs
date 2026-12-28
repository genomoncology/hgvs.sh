//! Tab-separated output shared by VCF and other commands.

use crate::cells;
use std::io::{self, Write};

/// Cells of our own, or that can't run as a formula already.
pub fn write_tsv_cells(cells: &[&str], out: &mut dyn Write) -> io::Result<()> {
    write_cells(cells, None, cells::sanitize, out)
}

/// The cells of a result, where a name from a file or the service's words can stand.
pub fn write_tsv_cells_with_source(
    cells: &[&str],
    after_status: Option<&str>,
    out: &mut dyn Write,
) -> io::Result<()> {
    write_cells(cells, after_status, cells::inert, out)
}

fn write_cells(
    cells: &[&str],
    after_status: Option<&str>,
    as_cell: impl Fn(&str) -> String,
    out: &mut dyn Write,
) -> io::Result<()> {
    for (idx, cell) in cells.iter().enumerate() {
        if idx > 0 {
            out.write_all(b"\t")?;
        }
        if idx == 2
            && let Some(extra) = after_status
        {
            let clean_extra = cells::sanitize(extra);
            out.write_all(clean_extra.as_bytes())?;
            out.write_all(b"\t")?;
        }
        out.write_all(as_cell(cell).as_bytes())?;
    }
    out.write_all(b"\n")
}
