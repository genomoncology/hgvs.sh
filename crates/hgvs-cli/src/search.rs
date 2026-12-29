//! `hgvs search`: every candidate for a name, as lines of text or rows of a table.

use super::{
    InputPlan, Output, Row, no_own_record, run_inputs,
    table::{TsvRow, header_source_cell, write_tsv_cells_with_source},
    write_clinvar_summary,
};
use hgvs_sh::{
    AlsoListed, Candidates, Client, ClinVar, DnaChange, ReadAs, SearchBatchRequest, SearchKind,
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

fn write_meaning(
    input: &str,
    of: &Candidates<'_>,
    answer: &mut Option<&StandsOut>,
    out: &mut dyn Write,
) -> io::Result<()> {
    if let Some(rename) = of.rename() {
        writeln!(out, "{input}\tnote: {}", escaped(&rename))?;
    }
    let variant = escaped(of.variant);
    let means = match of.means {
        "stop" => Some("X may mean a stop.".to_owned()),
        "any_change" => Some("X may mean any change there.".to_owned()),
        _ => of.another_name(),
    };
    if let Some(means) = means {
        writeln!(
            out,
            "{input}\tnote: {means} These are the changes for {variant}:"
        )?;
    }
    if let Some(has) = of.canonical_has {
        let there = match &has.amino_acid {
            Some(amino_acid) => format!("which has {} there", escaped(amino_acid)),
            None => "whose protein is shorter".to_owned(),
        };
        let transcript = escaped(&has.transcript);
        writeln!(
            out,
            "{input}\tnote: not on the default transcript {transcript}, {there}"
        )?;
    }
    if !of.older_count.is_empty() {
        let names = of.older_names().join(" or ");
        writeln!(
            out,
            "{input}\tnote: a paper with an older count may mean {names}"
        )?;
    }
    write_also_listed(input, of.also_listed, out)?;
    if of.changes.is_empty() {
        writeln!(out, "{input}\tnote: no DNA change was found for this")?;
    }
    for change in of.changes {
        write_change(input, of.gene, change, out)?;
        if let Some(one) = answer.take_if(|one| change.address.as_ref() == Some(&one.address)) {
            write!(out, "\tanswer: {}", escaped(&one.because))?;
        }
        writeln!(out)?;
    }
    Ok(())
}

/// Each other variant that ClinVar lists under the name, on a line of its own.
fn write_also_listed(input: &str, others: &[AlsoListed], out: &mut dyn Write) -> io::Result<()> {
    for other in others {
        let (name, variant) = (escaped(&other.name), escaped(&other.variant));
        write!(
            out,
            "{input}\tnote: ClinVar also lists {name} as another name for {variant}"
        )?;
        if let Some(protein) = &other.protein {
            write!(out, " ({})", escaped(protein))?;
        }
        write_clinvar(other.clinvar.as_ref(), out)?;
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

/// How the name of one variant was read, on one line, and the other variants with that name. `on`
/// says on which transcript its protein change fits, if not on the gene's default one.
fn reading(input: &str, read: &ReadAs, on: Option<&str>, out: &mut dyn Write) -> io::Result<()> {
    let (name, assembly) = (escaped(&read.name), escaped(&read.assembly));
    write!(out, "{input}\tread as {name} on {assembly}")?;
    if read.assembly_from == "text" {
        write!(out, ", as written")?;
    }
    if let Some(listed) = &read.old_name {
        let listed = escaped(listed);
        write!(out, "\tClinVar lists {listed} as another name for it")?;
    }
    if let Some(today) = &read.by_todays_numbers {
        let today = escaped(today);
        write!(out, "\tby today's numbers the text would mean {today}")?;
    }
    if read.chose_default_transcript {
        write!(
            out,
            "\tthe gene's default transcript, and the paper may mean another"
        )?;
    }
    match (read.protein_agrees, on) {
        (_, Some(said)) => write!(out, "\t{}", escaped(said))?,
        (Some(true), None) => write!(out, "\tthe protein name agrees")?,
        (Some(false), None) => write!(out, "\tthe protein name differs")?,
        (None, None) => {}
    }
    match read.rsid_agrees {
        Some(true) => write!(out, "\tthe rs number agrees")?,
        Some(false) => write!(out, "\tClinVar gives another rs number")?,
        None => {}
    }
    if let Some(other) = &read.also_fits {
        let other = escaped(other);
        write!(
            out,
            "\tthis number also fits on {other}, so check the paper's build"
        )?;
    }
    if let Some(parts) = read.not_compared.as_ref().filter(|parts| !parts.is_empty()) {
        let parts: Vec<_> = parts.iter().map(|part| escaped(part)).collect();
        write!(out, "\tnot compared: {}", parts.join("; "))?;
    }
    writeln!(out)?;
    write_also_listed(input, read.also_listed.as_deref().unwrap_or_default(), out)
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
        for said in self.said().into_iter().flatten() {
            writeln!(out, "{input}\tnote: {}", escaped(said))?;
        }
        match self.kind() {
            SearchKind::Changes | SearchKind::Readings => {
                let mut answer = self.answer.as_deref();
                for meaning in self.meanings() {
                    write_meaning(input, &meaning, &mut answer, out)?;
                }
                Ok(())
            }
            SearchKind::Variant => {
                match &self.read_as {
                    Some(read) if read.said.is_some() => {
                        write_also_listed(
                            input,
                            read.also_listed.as_deref().unwrap_or_default(),
                            out,
                        )?;
                    }
                    Some(read) => reading(input, read, self.says_protein_on().as_deref(), out)?,
                    None => writeln!(
                        out,
                        "{input}\tnote: this service doesn't say how it read this name"
                    )?,
                }
                match self.record() {
                    Some(record) => record.text("search", out),
                    None => Ok(()),
                }
            }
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
                    if !matches!(variant.clinvar, Some(ClinVar::Records { .. })) {
                        write!(out, "\tClinVar {}", variant.variant_id)?;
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
