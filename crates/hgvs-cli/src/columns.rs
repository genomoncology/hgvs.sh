//! `hgvs vcf --columns`: its line, and whether it needs a lookup.

use super::filter::refuse;
use hgvs_sh::vcf::{Source, TableColumns};
use std::process::ExitCode;

/// Read the line before anything else happens, so that a wrong one costs nothing.
pub(super) fn read(line: &str, json: bool) -> Result<TableColumns, ExitCode> {
    TableColumns::parse(line).map_err(|error| refuse("invalid_columns", line, &error, json))
}

/// Why the table can't do without a lookup, if it can't.
pub(super) fn needs_lookup(columns: &TableColumns) -> Option<String> {
    let (typed, _) = columns
        .iter()
        .find(|(_, column)| column.source() != Source::File)?;
    Some(format!(
        "The table asks for {typed}, which has to be looked up. Leave out --no-lookup."
    ))
}
