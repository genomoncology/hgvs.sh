//! Display the filters the session counted, verbatim.
use super::{PreparedSelection, Vcf, report, report_output_file_error, signals};
use hgvs_sh::{
    Cancel, ErrorEnvelope, OutputFormat, VcfError,
    vcf::session::{DiagramData, DiagramKind, DiagramWho, Explanation, Named, Slice},
};
use serde::Serialize;
use std::{
    io::{self, Write},
    process::ExitCode,
};

#[derive(Serialize)]
#[serde(untagged)]
enum Line {
    Count {
        group: String,
        part: String,
        count: usize,
        filter: String,
    },
    Omitted {
        group: String,
        omitted: &'static str,
    },
}

fn lines(group: &str, data: DiagramData, out: &mut Vec<Line>) {
    let mut add = |name: &str, item: Slice| {
        out.push(Line::Count {
            group: group.into(),
            part: item.id.unwrap_or(name).into(),
            count: item.count,
            filter: item.filter,
        })
    };
    match data {
        DiagramData::Circles {
            whole,
            parts,
            unsettled,
            none,
            questions,
            two_hits_omitted,
            passed_tumor_only,
            ..
        } => {
            add("whole", whole);
            for p in parts {
                add("", p);
            }
            add("unsettled", unsettled);
            add("none", none);
            if let Some(p) = passed_tumor_only {
                add("passedTumorOnly", p);
            }
            for q in questions.into_iter().flatten() {
                for (part, count, filter) in [
                    ("count", q.count, q.filter),
                    ("wellRead", q.well_read, q.well_read_filter),
                    ("notWellRead", q.not_well_read, q.not_well_read_filter),
                    (
                        "withoutAReading",
                        q.without_a_reading,
                        q.without_a_reading_filter,
                    ),
                    ("unknown", q.unknown, q.unknown_filter),
                ] {
                    out.push(Line::Count {
                        group: "questions".into(),
                        part: format!("{}.{part}", q.id),
                        count,
                        filter,
                    });
                }
            }
            if let Some(omitted) = two_hits_omitted {
                out.push(Line::Omitted {
                    group: "two_hits".into(),
                    omitted,
                });
            }
        }
        DiagramData::Bars {
            total,
            bars,
            not_counted,
            unknown,
            ..
        } => {
            add("total", total);
            for b in bars {
                add("", b);
            }
            add("notCounted", not_counted);
            if let Some(u) = unknown {
                add("unknown", u);
            }
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Report {
    Counts(Vec<Line>),
    Why(Explanation),
}

impl Report {
    fn diagnostics(&self, failed: usize, json: bool) {
        let mut details = serde_json::Map::new();
        if json
            && let Self::Why(answer) = self
            && (answer.more > 0 || answer.incomplete)
        {
            details.insert("more".into(), answer.more.into());
            details.insert("incomplete".into(), answer.incomplete.into());
        }
        if failed > 0 {
            let noun = if failed == 1 { "lookup" } else { "lookups" };
            let mut text = format!("{failed} {noun} failed");
            if matches!(self, Self::Counts(_)) {
                text.push_str(", so these numbers can be too low");
            }
            text.push('.');
            if !json {
                crate::terminal::write_line(&text);
                return;
            }
            details.insert("failed".into(), failed.into());
            details.insert("message".into(), text.into());
        }
        if !details.is_empty() {
            crate::terminal::write_json(&details);
        }
    }
}

impl Vcf {
    fn report_lines(
        &self,
        selection: &PreparedSelection,
        lines_read: super::Lines,
    ) -> Result<(Report, super::Summary), VcfError> {
        let named = Named {
            assembly: selection
                .explicit_assembly
                .then(|| selection.assembly.clone()),
            over_header: self.force_assembly.is_some(),
        };
        let token = Cancel::new();
        let stop = token.clone();
        let _active = signals::on_interrupt(move || stop.cancel());
        let mut vcf = hgvs_sh::Vcf::open_named(
            &self.input,
            named,
            token,
            self.pipe(),
            &selection.transcripts,
            lines_read
                .search
                .as_ref()
                .map(|s| (s, lines_read.filter.as_ref())),
            |header| Self::settle_build(header, selection),
        )?
        .roles(self.people.roles());
        if let Some(path) = self.people.ped() {
            vcf = vcf.ped(path)?;
        }
        if let Some(sample) = &self.sample {
            vcf = vcf.sample(sample);
        }
        if let Some(client) = &selection.client {
            vcf = vcf.with_client(client);
        }
        if let Some(search) = lines_read.search {
            return vcf
                .why(search, self.filter.as_deref(), self.keep_unknown)
                .map(|(answer, summary)| (Report::Why(answer), summary));
        }
        let mut out = Vec::new();
        let (charts, summary) = vcf.diagrams(self.filter.as_deref())?;
        for (kind, who, data) in charts {
            let kind = match kind {
                DiagramKind::Family => "family",
                DiagramKind::TumorNormal => "tumor_normal",
                DiagramKind::Shares => "shares",
                DiagramKind::Effects => "effects",
            };
            let group = match who {
                None => kind.to_owned(),
                Some(DiagramWho::Child) => format!("child.{kind}"),
                Some(DiagramWho::Tumor) => format!("tumor.{kind}"),
            };
            match data {
                Some(data) => lines(&group, data, &mut out),
                None => out.push(Line::Omitted {
                    group,
                    omitted: "Lookups disabled",
                }),
            }
        }
        Ok((Report::Counts(out), summary))
    }

    pub(super) fn run_report(
        &self,
        selection: PreparedSelection,
        lines_read: super::Lines,
    ) -> io::Result<ExitCode> {
        let json = selection.json_stderr;
        let (rows, summary) = match self.report_lines(&selection, lines_read) {
            Ok(rows) => rows,
            Err(e) => {
                let code = match e.code() {
                    "io_error" => 5,
                    "connection_error" => e.lookup_failure().map_or(4, super::exit_code),
                    "cancelled" => 130,
                    _ => 2,
                };
                return Ok(report(
                    json,
                    code,
                    &ErrorEnvelope::new(e.code(), &e.to_string()),
                ));
            }
        };
        rows.diagnostics(summary.faults(), selection.json_report);
        let mut out = Vec::new();
        let format = if selection.json_report {
            serde_json::to_writer(&mut out, &rows)?;
            out.push(b'\n');
            OutputFormat::Json
        } else if let Report::Counts(rows) = rows {
            writeln!(out, "group\tpart\tcount\tfilter")?;
            for row in rows {
                let cells = match row {
                    Line::Count {
                        group,
                        part,
                        count,
                        filter,
                    } => [group, part, count.to_string(), filter],
                    Line::Omitted { group, omitted } => {
                        [group, omitted.into(), String::new(), String::new()]
                    }
                };
                hgvs_sh::tsv::write_tsv_cells_with_source(
                    &cells.each_ref().map(String::as_str),
                    None,
                    &mut out,
                )?;
            }
            OutputFormat::Tsv
        } else {
            if let Report::Why(answer) = rows {
                for line in super::why::lines(&answer, false) {
                    writeln!(out, "{line}")?
                }
            }
            OutputFormat::Text
        };
        if let Some(path) = &self.output {
            let write = hgvs_sh::vcf_stream::file(path).and_then(|mut file| {
                file.write_all(&out)?;
                file.commit()
            });
            if let Err(e) = write {
                return Ok(report_output_file_error(path, &e, json));
            }
        } else {
            let mut stdout = crate::terminal::out(format);
            stdout.write_all(&out)?;
            stdout.flush()?;
        }
        Ok(super::VcfFlags {
            fail_on_item_error: false,
            quiet: true,
            json,
        }
        .finish(&summary, true, false))
    }
}
