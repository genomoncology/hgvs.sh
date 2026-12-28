//! `hgvs vcf --sort`: read and check the requested order.

use super::filter::{refuse, wants_lookup};
use hgvs_sh::vcf::SortOrder;
use std::process::ExitCode;

/// Read the line before anything else happens, so that a wrong one costs nothing.
pub(super) fn read(line: &str, json: bool) -> Result<SortOrder, ExitCode> {
    SortOrder::parse(line).map_err(|error| refuse("invalid_sort", line, &error, json))
}

/// Why the order can't do without a lookup, if it can't.
pub(super) fn needs_lookup(order: &SortOrder) -> Option<String> {
    wants_lookup("sort", &|column| order.names(&|named| named == column))
}
