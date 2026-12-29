//! `hgvs gene`: one screen about a gene, or every one of its variants. The order is the service's.

use super::{
    Options, clinvar_heading, connect, diagnostic, early_structured_stderr,
    escape_service_text as escaped, exit_code, joined, output_status, progress::Progress, report,
    resolve_settings, setting_exit_code, signals, stderr,
};
use clap::Args;
use hgvs_sh::{
    Client, ClientOptions, ErrorEnvelope, Failure, Gene, GeneClassification, GeneGroup,
    GeneNeighbors, GeneReason, GeneRequest, GeneTranscript, GeneVariant, OutputFormat,
    SettingOrigin, cells::json_text,
};
use serde_json::json;
use std::{
    io::{self, Write},
    process::ExitCode,
};

/// Transcripts to show when none is the default. A gene can have more than a hundred.
const TRANSCRIPTS_SHOWN: usize = 10;

#[derive(Args)]
pub(super) struct GeneArgs {
    /// Symbol of the gene, such as BRCA1. Upper and lower case are the same.
    #[arg(value_name = "GENE")]
    gene: String,
    /// List every variant the service can list, one per line. Without it, show counts and highlights.
    #[arg(long)]
    all: bool,
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    assembly: Option<String>,
}

/// As for the other commands, except that a name of no gene is a refusal, and that a service without
/// the lists can't answer for any gene.
fn gene_exit_code(failure: &Failure) -> u8 {
    match failure.code() {
        "gene_not_found" | "invalid_input" => 1,
        "source_unavailable" => 4,
        _ => exit_code(failure),
    }
}

impl GeneArgs {
    pub(super) fn run(self, options: Options, flag_format: Option<OutputFormat>) -> ExitCode {
        let early = early_structured_stderr(flag_format);
        let names_build =
            self.assembly.is_some() || options.profile.is_some() || options.config.is_some();
        let settings = ClientOptions {
            allow_insecure_http: options.allows_insecure_http(),
            url: options.url,
            config: options.config,
            profile: options.profile,
            assembly: self.assembly.clone(),
            parallel: options.parallel,
            max_retries: options.max_retries,
            timeout_ms: options.timeout,
            ..Default::default()
        };
        let resolved = match resolve_settings(
            &[(&settings, SettingOrigin::Flag)],
            &[(flag_format, SettingOrigin::Flag)],
        ) {
            Ok(resolved) => resolved,
            Err(err) => return report(early, setting_exit_code(&err), &err.failure.body),
        };
        let format = resolved.format;
        let structured = format != OutputFormat::Text;
        if format == OutputFormat::Tsv && !self.all {
            let message = "A gene's totals have no table. Add --all for a table of its variants, or use --json.";
            return report(structured, 2, &ErrorEnvelope::new("usage", message));
        }
        let client = match connect(&resolved) {
            Ok(client) => client,
            Err(failure) => return report(structured, exit_code(&failure), &failure.body),
        };
        let request = GeneRequest::new(self.gene.as_str()).assembly(resolved.assembly);
        let done = if self.all {
            list(&client, request, format, options.quiet, names_build)
        } else {
            overview(&client, request, format, options.quiet, names_build)
        };
        output_status(structured, done)
    }
}

/// The option for the build, for a command to run next. The line that just ran can have chosen the
/// build. One from the environment or the usual settings holds for the next command as well.
fn same_build(gene: &Gene, names_build: bool) -> String {
    if names_build {
        format!(" --assembly {}", gene.assembly)
    } else {
        String::new()
    }
}

fn overview(
    client: &Client,
    request: GeneRequest,
    format: OutputFormat,
    quiet: bool,
    names_build: bool,
) -> io::Result<ExitCode> {
    let structured = format != OutputFormat::Text;
    let answer = match ask(client, quiet, move |client| client.gene(request)) {
        Ok(Ok(answer)) => answer,
        Ok(Err(failure)) => {
            return Ok(report(structured, gene_exit_code(&failure), &failure.body));
        }
        Err(signals::Interrupted) => return Ok(report_interrupt(structured, None)),
    };
    let mut text = Vec::new();
    if structured {
        serde_json::to_writer(&mut text, &answer)?;
        text.push(b'\n');
    } else {
        write_overview(&answer.result, names_build, &mut text)?;
    }
    let mut out = crate::terminal::out(format);
    out.write_all(&text)?;
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn write_overview(gene: &Gene, names_build: bool, out: &mut Vec<u8>) -> io::Result<()> {
    let name = escaped(&gene.gene);
    writeln!(out, "{}", names(gene))?;
    let release = gene.releases.get("clinvar").map_or("", String::as_str);
    writeln!(
        out,
        "{} in ClinVar, release {}, on {}",
        count(gene.variants, "variant"),
        escaped(release),
        gene.assembly
    )?;
    let own = gene.gene_from.transcripts;
    if own > 0 {
        writeln!(
            out,
            "{own} of them {} here because a transcript of {name} holds the change. ClinVar doesn't list {} under {name}.",
            if own == 1 { "is" } else { "are" },
            if own == 1 { "it" } else { "them" }
        )?;
    }
    if let Some(others) = &gene.in_other_genes {
        writeln!(out, "{}", elsewhere(others))?;
    }
    if gene.variants > 0 {
        write_group("Inherited disease", &gene.inherited, &["germline"], out)?;
        write_group(
            "Tumors",
            &gene.tumor,
            &["somatic_clinical_impact", "oncogenicity"],
            out,
        )?;
        if gene.without_classification > 0 {
            writeln!(
                out,
                "\n{} no classification for either",
                counted(gene.without_classification, "has", "have")
            )?;
        }
    }
    if !gene.not_listed.is_empty() {
        writeln!(out, "\nNot listed")?;
        for one in &gene.not_listed {
            writeln!(out, "  {}", reason(one))?;
        }
    }
    write_transcripts(gene, out)?;
    let unknown = gene.unknown();
    if !unknown.is_empty() {
        writeln!(
            out,
            "\nAlso in the answer, and new to this version of hgvs\n  {}",
            json_text(unknown)
        )?;
    }
    if gene.variants > 0 {
        let build = same_build(gene, names_build);
        writeln!(
            out,
            "\nEvery variant, in the service's order\n  hgvs gene {name} --all{build}"
        )?;
    }
    Ok(())
}

/// Ask for a gene, and tell a person who waits for long.
fn ask<T: Send + 'static>(
    client: &Client,
    quiet: bool,
    question: impl FnOnce(Client) -> T + Send + 'static,
) -> Result<T, signals::Interrupted> {
    let mut progress = Progress::for_single(quiet, client.target());
    signals::run_interruptible(client, || progress.tick_waiting(), question)
}

fn report_interrupt(structured: bool, done: Option<(u32, u32)>) -> ExitCode {
    let far = match done {
        Some((done, all)) => format!("stopped after {done} of {all} variants"),
        None => "stopped before the answer".to_owned(),
    };
    let mut body = ErrorEnvelope::new("interrupted", &far);
    if structured {
        body.error.message = format!("Interrupted by Ctrl-C; {far}");
        body.error.details = done.map(|(done, all)| json!({"completed": done, "variants": all}));
    }
    diagnostic(structured, &body);
    ExitCode::from(130)
}

/// Say how many of ClinVar's records a whole list lacks, which nobody could tell from it.
fn say_not_listed(gene: &Gene, structured: bool, names_build: bool) {
    let count = gene.not_listed.iter().map(|one| one.variants);
    let count = count.fold(0, u32::saturating_add);
    if count == 0 {
        return;
    }
    if structured {
        stderr::write_json(&json!({"not_listed": gene.not_listed}));
        return;
    }
    let name = escaped(&gene.gene);
    let build = same_build(gene, names_build);
    let verb = if count == 1 { "isn't" } else { "aren't" };
    stderr::write_line(&format!(
        "{count} of ClinVar's records for {name} {verb} in this list. hgvs gene {name}{build} says why."
    ));
}

/// Write each page as it comes. Only a list that is whole ends with success.
fn list(
    client: &Client,
    request: GeneRequest,
    format: OutputFormat,
    quiet: bool,
    names_build: bool,
) -> io::Result<ExitCode> {
    let structured = format != OutputFormat::Text;
    let mut variants = match ask(client, quiet, move |client| client.gene_variants(request)) {
        Ok(Ok(variants)) => variants,
        Ok(Err(failure)) => {
            return Ok(report(structured, gene_exit_code(&failure), &failure.body));
        }
        Err(signals::Interrupted) => return Ok(report_interrupt(structured, None)),
    };
    let all = variants.gene().variants;
    if all == 0 && format == OutputFormat::Text {
        let name = escaped(&variants.gene().gene);
        let why = if variants.gene().not_listed.is_empty() {
            format!("ClinVar has no record for {name}.")
        } else {
            let build = same_build(variants.gene(), names_build);
            format!("There is no variant to list. hgvs gene {name}{build} says why.")
        };
        stderr::write_line(&why);
    }
    if format == OutputFormat::Tsv {
        let header = GeneVariant::table_header().join("\t");
        writeln!(crate::terminal::out(format), "{header}")?;
    }
    let mut progress = Progress::for_variants(quiet, usize::try_from(all).ok());
    let _active = signals::watch(client);
    let release = variants.gene().releases.get("clinvar");
    let release = release.filter(|_| format == OutputFormat::Text);
    let mut heading = clinvar_heading(release.map(String::as_str));
    let mut done = 0;
    loop {
        let page = variants.next_page_with(|| progress.tick(done, 0));
        if signals::is_interrupted() {
            progress.clear();
            let done = u32::try_from(done).unwrap_or(all);
            return Ok(report_interrupt(structured, Some((done, all))));
        }
        let page = match page {
            None => {
                progress.clear();
                if all > 0 || structured {
                    say_not_listed(variants.gene(), structured, names_build);
                }
                return Ok(ExitCode::SUCCESS);
            }
            Some(Ok(page)) => page,
            Some(Err(failure)) => {
                progress.clear();
                return Ok(report(structured, gene_exit_code(&failure), &failure.body));
            }
        };
        let mut text = std::mem::take(&mut heading).into_bytes();
        for variant in &page {
            match format {
                OutputFormat::Json => serde_json::to_writer(&mut text, variant)?,
                OutputFormat::Tsv => {
                    text.extend_from_slice(variant.table_line(false).join("\t").as_bytes());
                }
                OutputFormat::Text => text.extend_from_slice(line(variant).as_bytes()),
            }
            text.push(b'\n');
        }
        progress.clear_before_stdout();
        {
            let mut out = crate::terminal::out(format);
            out.write_all(&text)?;
            out.flush()?;
        }
        done += page.len();
        progress.update(done, 0);
    }
}

/// The gene's name, and the other ones when it has several.
fn names(gene: &Gene) -> String {
    let name = escaped(&gene.gene);
    let typed = gene.input.trim();
    let is_other = |other: &str| !other.eq_ignore_ascii_case(&gene.gene);
    let mut said = if is_other(typed) {
        format!("{} is called {name} here", escaped(typed))
    } else {
        name
    };
    let theirs = gene.clinvar_names.iter().flatten();
    let theirs: Vec<_> = theirs
        .filter(|other| is_other(other) && !other.eq_ignore_ascii_case(typed))
        .cloned()
        .collect();
    if !theirs.is_empty() {
        said += &format!(", and {} in ClinVar", joined(&theirs, ", ", ""));
    }
    said
}

fn counted(number: u32, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}

fn count(number: u32, word: &str) -> String {
    counted(number, word, &format!("{word}s"))
}

fn elsewhere(others: &GeneNeighbors) -> String {
    let pathogenic = match others.pathogenic {
        0 => String::new(),
        count if count == others.variants => ", pathogenic or likely pathogenic,".to_owned(),
        count => format!(", {count} pathogenic or likely pathogenic,"),
    };
    format!(
        "{} of them{pathogenic} {} in another gene: {}",
        others.variants,
        if others.variants == 1 { "lies" } else { "lie" },
        joined(&others.genes, ", ", "")
    )
}

/// Why some records aren't in the list. A reason that is new to this version stands as it came.
fn reason(one: &GeneReason) -> String {
    let have = |what: &str| format!("{} {what}", counted(one.variants, "has", "have"));
    let are = |what: &str| format!("{} {what}", counted(one.variants, "is", "are"));
    match one.reason.as_str() {
        "no_exact_place" => {
            have("no exact place, as is usual for gains and losses of long stretches")
        }
        "no_change" => are("about the reference sequence itself, so nothing changes"),
        "limit_exceeded" => are("too long to look up"),
        "no_single_change" | "only_in_another_record" => are("about several changes together"),
        "as_haplotype" if one.variants == 1 => {
            are("in ClinVar as a haplotype of that change alone, so look it up by its name")
        }
        "as_haplotype" => {
            are("in ClinVar as haplotypes of one change alone, so look them up by their names")
        }
        "only_by_name" if one.variants == 1 => {
            have("an exact name in ClinVar but no place, so look it up by its name")
        }
        "only_by_name" => {
            have("an exact name in ClinVar but no place, so look them up by their names")
        }
        "not_found_again" => are("not found again at the place that ClinVar gives"),
        other => are(&format!("left out with the reason {}", escaped(other))),
    }
}

fn write_group(
    title: &str,
    group: &GeneGroup,
    kinds: &[&str],
    out: &mut Vec<u8>,
) -> io::Result<()> {
    writeln!(out, "\n{title}")?;
    if group.counts.is_empty() {
        return writeln!(out, "  No variant has a classification.");
    }
    let width = group
        .counts
        .iter()
        .map(|one| one.variants.to_string().len());
    let width = width.max().unwrap_or_default();
    for one in &group.counts {
        writeln!(
            out,
            "  {:>width$}  {}",
            one.variants,
            escaped(&one.summary())
        )?;
    }
    if group.top.is_empty() {
        return Ok(());
    }
    writeln!(out, "  Read first")?;
    let rows: Vec<_> = group.top.iter().map(|row| first(row, kinds)).collect();
    let widest = |cell: fn(&[String; 3]) -> &String| {
        let widths = rows.iter().map(|row| cell(row).chars().count());
        widths.max().unwrap_or_default()
    };
    let (change, protein) = (
        widest(|[change, ..]| change),
        widest(|[_, protein, _]| protein),
    );
    for [name, short, said] in &rows {
        writeln!(out, "    {name:<change$}  {short:<protein$}  {said}")?;
    }
    Ok(())
}

/// A variant to read first: its name, the protein change, and what ClinVar says of this kind.
fn first(row: &GeneVariant, kinds: &[&str]) -> [String; 3] {
    let name = row.name.as_ref();
    let change = name.and_then(|name| name.hgvs_c.as_deref());
    let protein = name.and_then(|name| name.protein.as_ref()?.hgvs_p.as_deref());
    // The accession of the protein belongs to the transcript, which stands beside it.
    let protein = protein.map(|name| name.split_once(':').map_or(name, |(_, short)| short));
    let of_kind = |one: &&GeneClassification| kinds.contains(&one.kind.as_str());
    let said: Vec<_> = row.clinvar.classifications.iter().filter(of_kind).collect();
    let said: Vec<_> = said
        .into_iter()
        .map(|one| {
            row.clinvar.qualify(
                one,
                match one.submissions {
                    Some(number) => format!("{}, {}", one.summary(), count(number, "submission")),
                    None => one.summary(),
                },
            )
        })
        .collect();
    [
        escaped(change.unwrap_or(&row.hgvs_g)),
        escaped(protein.unwrap_or("-")),
        escaped(&said.join("; ")),
    ]
}

/// The default transcripts, or the first ones if none is marked. For a gene without variants its
/// transcripts are the answer.
fn write_transcripts(gene: &Gene, out: &mut Vec<u8>) -> io::Result<()> {
    let is_marked = |one: &GeneTranscript| one.canonical || one.label.is_some();
    let show_all = gene.variants == 0 || !gene.transcripts.iter().any(is_marked);
    let shown = gene.transcripts.iter();
    let shown: Vec<_> = shown.filter(|one| show_all || is_marked(one)).collect();
    if gene.transcripts.is_empty() {
        return writeln!(out, "\nNo transcript");
    }
    writeln!(out, "\nTranscripts")?;
    for one in shown.iter().take(TRANSCRIPTS_SHOWN) {
        write!(out, "  {}", escaped(&one.transcript))?;
        let marks = [one.canonical.then_some("canonical"), one.label.as_deref()];
        let marks: Vec<_> = marks.into_iter().flatten().map(escaped).collect();
        if !marks.is_empty() {
            write!(out, "  [{}]", marks.join(", "))?;
        }
        for partner in [&one.protein, &one.mane_ensembl].into_iter().flatten() {
            write!(out, "  {}", escaped(partner))?;
        }
        writeln!(out)?;
    }
    let left = gene.transcripts.len() - shown.len().min(TRANSCRIPTS_SHOWN);
    if left > 0 {
        writeln!(out, "  {left} more, which --json lists")?;
    }
    Ok(())
}

/// One variant on one line, with a tab between its parts.
fn line(row: &GeneVariant) -> String {
    let own = |text: &Option<String>| escaped(text.as_deref().unwrap_or_default());
    let mut parts = vec![own(&row.input), own(&row.gene), escaped(&row.hgvs_g)];
    if let Some(on_y) = &row.hgvs_g_on_y {
        parts.push(escaped(on_y));
    }
    match &row.name {
        Some(name) => {
            let change = name.hgvs_c.as_ref().unwrap_or(&name.transcript);
            parts.push(escaped(change));
            if let Some(protein) = &name.protein {
                parts.push(match (&protein.hgvs_p, protein.prediction.as_str()) {
                    (Some(protein), _) => escaped(protein),
                    (None, "absent") => "no protein prediction".to_owned(),
                    (None, other) => format!("protein {}", escaped(other)),
                });
            }
            parts.extend(name.consequence.as_deref().map(escaped));
            if let Some(place) = &name.location {
                let number = place.number.map(|number| format!(" {number}"));
                let total = place.total.map(|total| format!("/{total}"));
                parts.push(format!(
                    "{}{}{}",
                    escaped(&place.region),
                    number.unwrap_or_default(),
                    total.unwrap_or_default()
                ));
            }
        }
        None => parts.push("no name on a transcript of this gene".to_owned()),
    }
    if let Some(genes) = &row.lies_in {
        parts.push(format!("lies in {}", joined(genes, ", ", "")));
    }
    if row.gene_from != "clinvar" {
        parts.push(format!("in this gene by its {}", escaped(&row.gene_from)));
    }
    parts.push(format!("ClinVar {}", row.clinvar.variant_id));
    let said = row.clinvar.classifications.iter().map(|one| {
        let review = one.review_status.as_ref();
        let review = review.map(|review| format!(" ({})", escaped(review)));
        format!(
            "{}: {}{}",
            escaped(&one.kind),
            escaped(&row.clinvar.qualify(one, one.summary())),
            review.unwrap_or_default()
        )
    });
    parts.push(format!("[{}]", said.collect::<Vec<_>>().join(", ")));
    parts.push(count(row.clinvar.submissions, "submission"));
    parts.extend(row.warnings().map(|note| escaped(&note)));
    let unknown = row.unknown();
    if !unknown.is_empty() {
        parts.push(format!("more {}", json_text(unknown)));
    }
    parts.join("\t")
}
