//! What to say about a whole table, in the words that fit who asks.

use super::{
    AboutColumn, Asker, Missing, Questions, Refusal, Settles, Tally, is_read, reading::OLDER,
};

/// A sentence about a whole table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    /// The sentence.
    pub text: String,
    /// Whether it holds even for somebody who wants to hear little.
    pub is_warning: bool,
    /// The choice that helps, with its value.
    pub choice: Option<(Settles, &'static str)>,
}

impl Refusal {
    /// The reason, and what helps.
    pub fn advice(&self, asker: Asker) -> String {
        let is_page = asker == Asker::Page;
        let help = match self.missing {
            None => String::new(),
            Some(Missing::Gene) if is_page => {
                " Name the gene or the transcript of the table, such as BRAF or NM_004333.6, or choose the column with it.".to_owned()
            }
            Some(Missing::Gene) => {
                " Add --on with the gene or the transcript, such as --on BRAF or --on NM_004333.6, or name the column with --gene-column or --transcript-column.".to_owned()
            }
            Some(Missing::Star { number, .. }) => {
                let how = if is_page {
                    format!("choose DNA change for column {number}")
                } else {
                    format!("choose it with --dna-column {number}")
                };
                format!(" If each row is about one star name and not about a person, {how}.")
            }
            Some(Missing::Changes) if is_page => {
                " Choose the column with the DNA change or the protein change.".to_owned()
            }
            Some(Missing::Changes) => {
                " Name the column with --dna-column or --protein-column.".to_owned()
            }
            Some(Missing::ColumnAssembly(build)) if !is_read(build) => {
                " The service reads GRCh37 and GRCh38. Convert the places to one of them first, or correct the heading if it is wrong.".to_owned()
            }
            Some(Missing::Assembly(build)) if !is_read(build) => {
                let choose = if is_page {
                    "choose the build that they are on"
                } else {
                    "add --assembly with the build that they are on"
                };
                format!(
                    " The service reads GRCh37 and GRCh38. Convert the places to one of them first, or {choose}."
                )
            }
            Some(Missing::Assembly(build)) => {
                let (choose, other) = (asker.choose(build, true), Questions::other_build(build));
                let or = if is_page { other.to_owned() } else { format!("--assembly {other}") };
                format!(" {choose}, or {or} if the changes are on {other} after all.")
            }
            Some(Missing::ColumnAssembly(build)) => {
                let choose = asker.choose(build, true);
                format!(" {choose}, or correct the heading if it is wrong.")
            }
        };
        format!("{}{help}", self.message)
    }
}

impl Tally {
    /// The numbers of rows in one line.
    pub fn line(&self) -> String {
        let differ = match self.differ {
            0 => String::new(),
            1 => " 1 differs from ClinVar.".to_owned(),
            count => format!(" {count} differ from ClinVar."),
        };
        let rows = |count: usize| if count == 1 { "row" } else { "rows" };
        format!(
            "{} {} in, {} {} out: {} ok, {} to check, {} not read, {} without a variant.{differ}",
            self.rows_in,
            rows(self.rows_in),
            self.rows_out,
            rows(self.rows_out),
            self.ok,
            self.check,
            self.not_read,
            self.without,
        )
    }

    /// What the answers say about a table that was read on `build`. `place` says how a person finds
    /// the column with a number, counted from 1.
    pub fn remarks(
        &self,
        build: &str,
        has_frequencies: bool,
        asker: Asker,
        place: impl Fn(usize) -> String,
    ) -> Vec<Remark> {
        let mut remarks = Vec::new();
        let mut says = |text, is_warning, choice| {
            remarks.push(Remark {
                text,
                is_warning,
                choice,
            });
        };
        if self.faults > 0 {
            let text = match self.faults {
                1 => "The service failed on 1 change, and its row says so. Ask again.".to_owned(),
                count => {
                    format!(
                        "The service failed on {count} changes, and their rows say so. Ask again."
                    )
                }
            };
            says(text, true, None);
        }
        let fallback = (self.frequencies.is_empty() && !has_frequencies).then_some(build);
        let missing = self
            .frequencies
            .iter()
            .filter(|(_, has)| !**has)
            .map(|(name, _)| name.as_str());
        for build in missing.chain(fallback) {
            let text = format!(
                "The service has no gnomAD frequencies for {build}, so that column says \"not available\"."
            );
            says(text, true, None);
        }
        remarks.extend(AboutColumn::remarks(
            &self.columns,
            &self.marks,
            asker,
            place,
        ));
        let mut says = |text, is_warning, choice| {
            remarks.push(Remark {
                text,
                is_warning,
                choice,
            });
        };
        if self.no_transcript > 0 && build != OLDER {
            let count = match self.no_transcript {
                1 => "1 change is".to_owned(),
                count => format!("{count} changes are"),
            };
            let try_it = match asker {
                Asker::Command => format!("try --assembly {OLDER}"),
                Asker::Page => format!("try {OLDER} as its genome build"),
            };
            let text = format!(
                "{count} on a transcript that the service doesn't have on {build}. Papers on {OLDER} use older versions, so {try_it}."
            );
            says(text, false, Some((Settles::Assembly, OLDER)));
        }
        let option = |build: &str| format!("--assembly {build}");
        let other = self.misfits.other_assembly("table", option);
        if let Some(other) = other {
            let choice = (Settles::Assembly, Questions::other_build(build));
            let text = match asker {
                Asker::Command => other.line(),
                Asker::Page => {
                    let choose = asker.choose(other.assembly, false);
                    format!("{} If it is, {choose}.", other.note)
                }
            };
            says(text, true, Some(choice));
        }
        let fails = self.misfits.fails();
        if let Some(wrong) = self.misfits.wrong_bases("table").filter(|_| fails) {
            says(wrong.note, true, None);
        }
        remarks
    }
}
