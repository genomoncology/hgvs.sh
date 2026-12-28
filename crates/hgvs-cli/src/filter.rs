//! The filter line of `hgvs vcf --filter`: its errors, the sample it reads and the list of fields.

use super::{report, resolve_flag_or_env_format, stderr, table::write_tsv_cells};
use hgvs_sh::{
    ErrorEnvelope, OutputFormat, excerpt,
    filter::{Field, Filter, FilterError, Kind, Owner},
    vcf::{COLUMNS, Column, ONLY_COLUMNS, TableColumn, listed_columns, read_filter},
};
use std::{
    io::{self, Write},
    process::ExitCode,
};

const POINTER_CHARS: usize = 72;

/// Read the line before anything else happens, so that a wrong one costs nothing.
pub(super) fn read(line: &str, json: bool) -> Result<Filter<Column>, ExitCode> {
    read_filter(line).map_err(|error| refuse("invalid_filter", line, &error, json))
}

/// Report a line that can't be used, and point at the wrong word.
pub(super) fn refuse(code: &str, line: &str, error: &FilterError, json: bool) -> ExitCode {
    let mut body = ErrorEnvelope::new(code, &error.message);
    body.error.details = serde_json::to_value(error).ok();
    let code = report(json, 2, &body);
    if !json {
        stderr::write_bytes(pointer(line, error).as_bytes());
    }
    code
}

/// The part of the line around the error, with a mark under the wrong word.
fn pointer(line: &str, error: &FilterError) -> String {
    let before = error.position - 1;
    let skipped = before.saturating_sub(POINTER_CHARS / 2);
    let part: String = line.chars().skip(skipped).take(POINTER_CHARS).collect();
    if part.trim().is_empty() {
        return String::new();
    }
    let indent = " ".repeat(before - skipped);
    let marks = "^".repeat(error.length.clamp(1, POINTER_CHARS - indent.len()));
    format!("  {}\n  {indent}{marks}\n", excerpt(&part))
}

/// Why the filter can't do without a lookup, if it can't.
pub(super) fn needs_lookup(filter: &Filter<Column>) -> Option<String> {
    wants_lookup("filter", &|column| filter.names(&|named| named == column))
}

/// The message about the first field that `what` names and that only a lookup can fill.
pub(super) fn wants_lookup(what: &str, names: &impl Fn(Column) -> bool) -> Option<String> {
    let field = hgvs_sh::vcf::lookup_field(names)?;
    Some(format!(
        "The {what} asks about {}, which has to be looked up. Leave out --no-lookup.",
        field
    ))
}

/// `hgvs filter-fields`. It needs no file, settings or service.
pub(super) fn print_fields(flag_format: Option<OutputFormat>) -> io::Result<ExitCode> {
    let format = match resolve_flag_or_env_format(flag_format) {
        Ok(format) => format,
        Err(body) => return Ok(report(false, 5, &body)),
    };
    if format == OutputFormat::Json {
        let mut out = Vec::new();
        for column in listed_columns() {
            serde_json::to_writer(&mut out, &column)?;
            out.push(b'\n');
        }
        return write_out(&out);
    }
    let mut out = Vec::new();
    if format == OutputFormat::Tsv {
        write_tsv_cells(
            &[
                "name", "type", "values", "meaning", "example", "sorts", "column", "without",
            ],
            &mut out,
        )?;
    }
    for field in COLUMNS {
        let sorts = field.id.sorts();
        let column = TableColumn::Field(field).header();
        match format {
            OutputFormat::Json => {}
            OutputFormat::Tsv => {
                let (kind, values) = kind(field);
                let sorts = if sorts { "yes" } else { "no" };
                let [name, meaning, example] = [field.name, field.meaning, field.example];
                let without = field.without.join("|");
                let cells = [
                    name, kind, &values, meaning, example, sorts, column, &without,
                ];
                write_tsv_cells(&cells, &mut out)?;
            }
            OutputFormat::Text => {
                writeln!(out, "{:<16} {}", field.name, field.meaning)?;
                if let Kind::Choice(words) | Kind::Terms(words) = field.kind {
                    writeln!(out, "{:<16} Words: {}", "", words.join("; "))?;
                }
                if !field.without.is_empty() {
                    writeln!(out, "{:<16} For no value: {}", "", field.without.join("; "))?;
                }
                if sorts {
                    writeln!(out, "{:<16} Works with --sort too.", "")?;
                }
                if column != field.name {
                    writeln!(out, "{:<16} A table calls it {column}.", "")?;
                }
                let one = |owner: &Owner<Column>| format!("{}.{}", owner.name, field.name);
                let each: Vec<_> = field.owners.iter().map(one).collect();
                if !each.is_empty() {
                    writeln!(out, "{:<16} One person's: {}.", "", each.join(", "))?;
                }
                writeln!(out, "{:<16} {}", "", field.example)?;
            }
        }
    }
    if format == OutputFormat::Text {
        writeln!(out, "\nOnly for --columns:")?;
    }
    for only in ONLY_COLUMNS {
        let (name, meaning) = (only.name, only.meaning);
        match format {
            OutputFormat::Json => {}
            OutputFormat::Tsv => {
                write_tsv_cells(&[name, "column", "", meaning, "", "no", name, ""], &mut out)?;
            }
            OutputFormat::Text => writeln!(out, "{name}\n{:<16} {meaning}", "")?,
        }
    }
    write_out(&out)
}

fn write_out(out: &[u8]) -> io::Result<ExitCode> {
    let mut stdout = crate::terminal::out(OutputFormat::Text);
    stdout.write_all(out)?;
    stdout.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn kind(field: &Field<Column>) -> (&'static str, String) {
    match field.kind {
        Kind::Flag => ("flag", String::new()),
        Kind::Number => ("number", String::new()),
        Kind::Text => ("text", String::new()),
        Kind::Choice(words) => ("choice", words.join("|")),
        Kind::Terms(words) => ("terms", words.join("|")),
    }
}
