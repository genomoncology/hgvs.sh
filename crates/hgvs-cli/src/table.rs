//! Fixed-column tab-separated output for CLI commands and the interactive prompt.

use hgvs_sh::{
    AnnotationResult, CToGResult, GToCResult, NormalizeResult, ParseResult, Problem,
    ProteinProjectionResult, ReferenceCheck, ServiceInfo, ValidationIssue, ValidationResult, cells,
};
use std::io::{self, Write};

const PARSE_COLUMNS: &[&str] = &[
    "input",
    "status",
    "syntax",
    "hgvs",
    "accession",
    "molecule",
    "location",
    "edit",
    "predicted",
    "error_code",
    "error_message",
];

const VALIDATE_COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "valid",
    "syntax_ok",
    "reference_ok",
    "issues",
    "expected_ref",
    "observed_ref",
    "error_code",
    "error_message",
];

const NORMALIZE_COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "hgvs_g",
    "shift",
    "allele_key.chrom",
    "allele_key.pos",
    "allele_key.ref",
    "allele_key.alt",
    "edit_kind",
    "moved_by",
    "left_bound",
    "right_bound",
    "error_code",
    "error_message",
];

const G_TO_C_COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "canonical_set",
    "hgvs_g",
    "transcript",
    "catalog",
    "gene",
    "strand",
    "canonical",
    "label",
    "mane_ensembl",
    "chosen_version",
    "hgvs_c",
    "location.region",
    "location.number",
    "location.total",
    "releases",
    "error_code",
    "error_message",
];

const C_TO_G_COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "releases",
    "hgvs_g",
    "allele_key.chrom",
    "allele_key.pos",
    "allele_key.ref",
    "allele_key.alt",
    "error_code",
    "error_message",
];

const C_TO_P_COLUMNS: &[&str] = &[
    "input",
    "status",
    "assembly",
    "releases",
    "transcript",
    "protein.prediction",
    "protein.hgvs_p",
    "consequence",
    "so_terms",
    "codon",
    "location.region",
    "location.number",
    "location.total",
    "error_code",
    "error_message",
];

const INFO_COLUMNS: &[&str] = &[
    "version",
    "assembly",
    "sources",
    "fields",
    "releases",
    "catalogs",
    "transcript_ranking",
    "transports",
    "max_batch_size",
    "max_hgvs_len",
    "max_indel_span",
    "max_literal_insert_len",
    "max_body_bytes",
    "max_transcripts",
];

pub(super) trait TsvRow {
    fn tsv_column_count(annotate_fields: &[String]) -> usize;
    fn write_tsv_header(
        annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()>;
    fn write_tsv_rows(
        &self,
        annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()>;
}

/// Cells of our own, or that can't run as a formula already.
pub(super) fn write_tsv_cells(cells: &[&str], out: &mut dyn Write) -> io::Result<()> {
    write_cells(cells, None, cells::sanitize, out)
}

/// The cells of a result, where a name from a file or the service's words can stand.
pub(super) fn write_tsv_cells_with_source(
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

pub(super) fn header_source_cell(include_source_file: bool) -> Option<&'static str> {
    include_source_file.then_some("source_file")
}

pub(super) fn write_tsv_error_row(
    input: &str,
    source_file: Option<&str>,
    column_count: usize,
    error: &Problem,
    out: &mut dyn Write,
) -> io::Result<()> {
    let cells = cells::error(input, column_count, error);
    let cells: Vec<_> = cells.iter().map(String::as_str).collect();
    write_tsv_cells_with_source(&cells, source_file, out)
}

impl TsvRow for ParseResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        PARSE_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(PARSE_COLUMNS, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let location = match &self.location {
            Some(map) => serde_json::to_string(map).map_err(io::Error::other)?,
            None => String::new(),
        };
        let edit = serde_json::to_string(&self.edit).map_err(io::Error::other)?;
        let predicted = if self.predicted { "true" } else { "false" };
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.syntax,
                &self.hgvs,
                self.accession.as_deref().unwrap_or(""),
                &self.molecule,
                &location,
                &edit,
                predicted,
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for ValidationResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        VALIDATE_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(
            VALIDATE_COLUMNS,
            header_source_cell(include_source_file),
            out,
        )
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let valid = if self.valid { "true" } else { "false" };
        let syntax_ok = if self.syntax_ok { "true" } else { "false" };
        let reference_ok = match self.reference_ok {
            ReferenceCheck::Checked(true) => "true",
            ReferenceCheck::Checked(false) => "false",
            ReferenceCheck::Unchecked => "",
        };
        let mut issues = String::new();
        for (idx, issue) in self.issues.iter().enumerate() {
            if idx > 0 {
                issues.push('|');
            }
            match issue {
                ValidationIssue::InvalidInput { message, .. } => {
                    issues.push_str("invalid_input: ");
                    issues.push_str(message);
                }
                ValidationIssue::ReferenceMismatch { message, .. } => {
                    issues.push_str("reference_mismatch: ");
                    issues.push_str(message);
                }
            }
        }
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.assembly,
                valid,
                syntax_ok,
                reference_ok,
                &issues,
                self.expected_ref.as_deref().unwrap_or(""),
                self.observed_ref.as_deref().unwrap_or(""),
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for NormalizeResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        NORMALIZE_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(
            NORMALIZE_COLUMNS,
            header_source_cell(include_source_file),
            out,
        )
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let shift = self.shift.to_string();
        let pos = self.allele_key.pos.to_string();
        let edit_kind = self.edit_kind.to_string();
        let moved_by = self.moved_by.to_string();
        let left_bound = self.left_bound.to_string();
        let right_bound = self.right_bound.to_string();
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.assembly,
                &self.hgvs_g,
                &shift,
                &self.allele_key.chrom,
                &pos,
                &self.allele_key.reference,
                &self.allele_key.alt,
                &edit_kind,
                &moved_by,
                &left_bound,
                &right_bound,
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for GToCResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        G_TO_C_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(G_TO_C_COLUMNS, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let [region, number, total] = cells::location(self.location.as_ref());
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.assembly,
                self.canonical_set.as_deref().unwrap_or(""),
                &self.hgvs_g,
                &self.transcript,
                &self.catalog,
                &self.gene,
                &self.strand.to_string(),
                if self.canonical { "true" } else { "false" },
                self.label.as_deref().unwrap_or(""),
                self.mane_ensembl.as_deref().unwrap_or(""),
                self.chosen_version.as_deref().unwrap_or(""),
                &self.hgvs_c,
                &region,
                &number,
                &total,
                &cells::known_releases(&self.releases),
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for CToGResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        C_TO_G_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(C_TO_G_COLUMNS, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let pos = self.allele_key.pos.to_string();
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.assembly,
                &cells::known_releases(&self.releases),
                &self.hgvs_g,
                &self.allele_key.chrom,
                &pos,
                &self.allele_key.reference,
                &self.allele_key.alt,
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for ProteinProjectionResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        C_TO_P_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(C_TO_P_COLUMNS, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let prediction = self.protein.prediction.to_string();
        let so_terms = cells::joined(self.so_terms.iter().map(String::as_str));
        let codon = self.codon.map(|n| n.to_string()).unwrap_or_default();
        let [region, number, total] = cells::location(self.location.as_ref());
        write_tsv_cells_with_source(
            &[
                &self.input,
                "ok",
                &self.assembly,
                &cells::known_releases(&self.releases),
                &self.transcript,
                &prediction,
                self.protein.hgvs_p.as_deref().unwrap_or(""),
                &self.consequence,
                &so_terms,
                &codon,
                &region,
                &number,
                &total,
                "",
                "",
            ],
            source_file,
            out,
        )
    }
}

/// Put what the service adds in sentences before the releases and the two columns of a refusal. A
/// VCF's table has no such column, because its rows get no such sentence.
fn with_note<T>(mut cells: Vec<T>, note: T) -> Vec<T> {
    cells.insert(cells.len().saturating_sub(3), note);
    cells
}

impl TsvRow for AnnotationResult {
    fn tsv_column_count(annotate_fields: &[String]) -> usize {
        Self::table_header(annotate_fields).len() + 1
    }

    fn write_tsv_header(
        annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let cols = with_note(Self::table_header(annotate_fields), "note");
        write_tsv_cells_with_source(&cols, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let note = self.notes_for_table().join(" ");
        for cells in self.table_lines(annotate_fields) {
            let cells = with_note(cells, note.clone());
            let cells: Vec<_> = cells.iter().map(String::as_str).collect();
            write_tsv_cells_with_source(&cells, source_file, out)?;
        }
        Ok(())
    }
}

impl TsvRow for ServiceInfo {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        INFO_COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        _include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells(INFO_COLUMNS, out)
    }

    fn write_tsv_rows(
        &self,
        _annotate_fields: &[String],
        _source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let transports = cells::joined(self.transports.iter().map(String::as_str));
        let max_batch = self.limits.max_batch_size.to_string();
        let max_hgvs = self.limits.max_hgvs_len.to_string();
        let max_indel = self.limits.max_indel_span.to_string();
        let max_insert = self.limits.max_literal_insert_len.to_string();
        let max_body = self.limits.max_body_bytes.to_string();
        let max_transcripts = self
            .limits
            .max_transcripts
            .map(|n| n.to_string())
            .unwrap_or_default();
        for assembly in &self.assemblies {
            let sources = cells::joined(assembly.sources.iter().map(String::as_str));
            let fields = cells::joined(assembly.fields.iter().map(String::as_str));
            let releases = cells::releases(&assembly.releases);
            let catalogs = cells::joined(assembly.catalogs.iter().map(String::as_str));
            let ranking = if assembly.transcript_ranking {
                "true"
            } else {
                "false"
            };
            write_tsv_cells(
                &[
                    &self.version,
                    &assembly.name,
                    &sources,
                    &fields,
                    &releases,
                    &catalogs,
                    ranking,
                    &transports,
                    &max_batch,
                    &max_hgvs,
                    &max_indel,
                    &max_insert,
                    &max_body,
                    &max_transcripts,
                ],
                out,
            )?;
        }
        Ok(())
    }
}
