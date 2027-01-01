//! `hgvs search`: every candidate for a name, as lines of text or rows of a table.

use super::{
    InputPlan, Output, Row, no_own_record, run_inputs,
    table::{TsvRow, header_source_cell, write_tsv_cells_with_source},
    write_clinvar_summary,
};
use hgvs_sh::{
    AlsoListed, Aside, Candidates, Client, ClinVar, DnaChange, SearchBatchRequest, SearchKind,
    SearchRequest, SearchResult, StandsOut,
    cells::{escaped, problem, sanitize},
};
use std::{
    io::{self, Write},
    process::ExitCode,
};

pub(super) fn run(client: &Client, plan: InputPlan, output: Output) -> io::Result<ExitCode> {
    run_inputs(
        client,
        plan,
        output,
        "search",
        |worker, variant| worker.search(SearchRequest::new(variant)),
        |answer| &answer.result,
        |worker, chunk| {
            let request = SearchBatchRequest::new(chunk);
            worker.search_batch(request).collect()
        },
    )
}

/// The sentences about an answer, in the order of the core. ClinVar's records of another variant stand
/// behind the sentence that names it.
pub(super) fn write_asides(
    input: &str,
    notes: Vec<Aside<'_>>,
    out: &mut dyn Write,
) -> io::Result<()> {
    for note in notes {
        write!(out, "{input}\tnote: {}", escaped(&note.text))?;
        write_clinvar(note.clinvar, out)?;
        writeln!(out)?;
    }
    Ok(())
}

fn write_meaning(
    input: &str,
    of: &Candidates<'_>,
    answer: &mut Option<&StandsOut>,
    out: &mut dyn Write,
) -> io::Result<()> {
    write_asides(input, of.notes(), out)?;
    for change in of.changes {
        write_change(input, of.gene, change, out)?;
        if let Some(one) = answer.take_if(|one| change.address.as_ref() == Some(&one.address)) {
            write!(out, "\tanswer: {}", escaped(&one.because))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn write_clinvar(clinvar: Option<&ClinVar>, out: &mut dyn Write) -> io::Result<()> {
    for said in clinvar.iter().flat_map(|found| found.listed_in_full()) {
        write!(out, "\t{}", escaped(&said))?;
    }
    match clinvar {
        Some(ClinVar::Records { records, .. }) => {
            for record in records {
                write!(out, "\t")?;
                write_clinvar_summary(record, out)?;
            }
            Ok(())
        }
        Some(found @ ClinVar::Empty { .. }) => match no_own_record(found) {
            Some(said) => write!(out, "\t{said}"),
            None => Ok(()),
        },
        None => Ok(()),
    }
}

fn write_change(
    input: &str,
    gene: &str,
    change: &DnaChange,
    out: &mut dyn Write,
) -> io::Result<()> {
    write!(
        out,
        "{}\t{}\t{}\t{}",
        input,
        escaped(gene),
        escaped(&change.hgvs_c),
        escaped(&change.hgvs_p)
    )?;
    for place in [&change.hgvs_g, &change.hgvs_g_on_y].into_iter().flatten() {
        write!(out, "\t{}", escaped(place))?;
    }
    if let Some(count) = change.bases_in_reference {
        write!(
            out,
            "\tthis genome already has {count} of the new bases, so ClinVar wasn't looked up"
        )?;
    }
    if let Some(error) = &change.error {
        let message = escaped(&problem(error));
        write!(out, "\t{}: {message}", escaped(&error.code))?;
    }
    if let Some(site) = change.splice_site() {
        write!(out, "\t{site}")?;
    }
    write_clinvar(change.clinvar.as_ref(), out)
}

impl Row for SearchResult {
    fn clinvar_from(&self) -> Option<&str> {
        let has_some = |others: &[AlsoListed]| others.iter().any(|other| other.clinvar.is_some());
        let of_read = self
            .read_as
            .as_ref()
            .and_then(|read| read.also_listed.as_deref());
        let is_said = self.variants.is_some()
            || self.clinvar.is_some()
            || of_read.is_some_and(has_some)
            || self.meanings().iter().any(|meaning| {
                has_some(meaning.also_listed)
                    || meaning
                        .older_count
                        .iter()
                        .any(|older| older.clinvar.is_some())
                    || meaning
                        .changes
                        .iter()
                        .any(|change| change.clinvar.is_some())
            });
        let release = self.releases.get("clinvar").filter(|_| is_said);
        release.map(String::as_str)
    }

    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        let input = &sanitize(&self.input);
        let (notes, read) = self.told();
        write_asides(input, notes, out)?;
        if !read.is_empty() {
            let read: Vec<_> = read.iter().map(|part| escaped(part)).collect();
            writeln!(out, "{input}\t{}", read.join("\t"))?;
        }
        match self.kind() {
            SearchKind::Changes | SearchKind::Readings => {
                let mut answer = self.answer.as_deref();
                for meaning in self.meanings() {
                    write_meaning(input, &meaning, &mut answer, out)?;
                }
                Ok(())
            }
            SearchKind::Variant => match self.record() {
                Some(record) => record.text("search", out),
                None => Ok(()),
            },
            SearchKind::Number => {
                for variant in self.variants.as_deref().unwrap_or_default() {
                    write!(out, "{input}")?;
                    for text in [
                        &variant.gene,
                        &variant.hgvs_c,
                        &variant.hgvs_p,
                        &variant.hgvs_g,
                        &variant.hgvs_g_on_y,
                    ]
                    .into_iter()
                    .flatten()
                    {
                        write!(out, "\t{}", escaped(text))?;
                    }
                    for note in variant.notes() {
                        write!(out, "\t{}", escaped(&note))?;
                    }
                    if let Some(id) = variant.variant_id
                        && !matches!(variant.clinvar, Some(ClinVar::Records { .. }))
                    {
                        write!(out, "\tClinVar {id}")?;
                    }
                    write_clinvar(variant.clinvar.as_ref(), out)?;
                    writeln!(out)?;
                }
                Ok(())
            }
            SearchKind::Unknown => writeln!(
                out,
                "{input}\tnote: this kind of answer is newer than this version of hgvs\t{}",
                self.more_text()
            ),
        }
    }
}

impl TsvRow for SearchResult {
    fn tsv_column_count(_annotate_fields: &[String]) -> usize {
        Self::table_header().len()
    }

    fn write_tsv_header(
        _annotate_fields: &[String],
        include_source_file: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        write_tsv_cells_with_source(
            Self::table_header(),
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
        for cells in self.table_lines(false) {
            let cells: Vec<_> = cells.iter().map(String::as_str).collect();
            write_tsv_cells_with_source(&cells, source_file, out)?;
        }
        Ok(())
    }
}
