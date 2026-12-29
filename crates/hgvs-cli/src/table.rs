//! Fixed-column tab-separated output for CLI commands and the interactive prompt.

pub(super) use hgvs_sh::tsv::{write_tsv_cells, write_tsv_cells_with_source};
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
    "note",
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
    "note",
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
    "note",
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
    "note",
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
    "note",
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
    /// The headers, if they are the same whatever was asked for.
    const COLUMNS: &'static [&'static str] = &[];

    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        Self::COLUMNS.len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(Self::COLUMNS, header_source_cell(include_source_file), out)
    }

    fn write_tsv_rows(
        &self,
        annotate_fields: &[String],
        source_file: Option<&str>,
        out: &mut dyn Write,
    ) -> io::Result<()>;
}

pub(super) fn header_source_cell(include_source_file: bool) -> Option<&'static str> {
    include_source_file.then_some("source_file")
}

pub(super) fn write_tsv_error_row<T: TsvRow>(
    input: &str,
    source_file: Option<&str>,
    annotate_fields: &[String],
    error: &Problem,
    out: &mut dyn Write,
) -> io::Result<()> {
    let mut cells = cells::error(input, T::tsv_column_count(annotate_fields), error);
    // The two cells of a refusal come last, or before the note.
    if T::COLUMNS.last() == Some(&"note") {
        cells.remove(2);
        cells.push(String::new());
    }
    let cells: Vec<_> = cells.iter().map(String::as_str).collect();
    write_tsv_cells_with_source(&cells, source_file, out)
}

impl TsvRow for ParseResult {
    const COLUMNS: &'static [&'static str] = PARSE_COLUMNS;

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
    const COLUMNS: &'static [&'static str] = VALIDATE_COLUMNS;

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
                &self.notes().join(" "),
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for NormalizeResult {
    const COLUMNS: &'static [&'static str] = NORMALIZE_COLUMNS;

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
                &self.notes().join(" "),
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for GToCResult {
    const COLUMNS: &'static [&'static str] = G_TO_C_COLUMNS;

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
                &self.notes().join(" "),
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for CToGResult {
    const COLUMNS: &'static [&'static str] = C_TO_G_COLUMNS;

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
                &self.notes().join(" "),
            ],
            source_file,
            out,
        )
    }
}

impl TsvRow for ProteinProjectionResult {
    const COLUMNS: &'static [&'static str] = C_TO_P_COLUMNS;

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
                &self.notes().join(" "),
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
        for (i, cells) in self.table_lines(annotate_fields).into_iter().enumerate() {
            let name = self.names.as_ref().and_then(|rows| rows.get(i));
            let cells = with_note(cells, self.notes_of_row(name).join(" "));
            let cells: Vec<_> = cells.iter().map(String::as_str).collect();
            write_tsv_cells_with_source(&cells, source_file, out)?;
        }
        Ok(())
    }
}

impl TsvRow for ServiceInfo {
    const COLUMNS: &'static [&'static str] = INFO_COLUMNS;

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
