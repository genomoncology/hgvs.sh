//! What a page and a terminal say about a table, in the same words.

use super::super::super::grouped;
use super::super::{Holds, Stage};
use super::plan::{Column, Later, OneTable, Sent};

/// What came of a row that wasn't asked about.
pub const NOT_LOOKED_UP: &str = "Not looked up";
/// The same if something was asked, and not everything.
pub const NOT_FINISHED: &str = "Not finished";

/// "1 row", "3,684 rows".
fn counted(count: usize, one: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{} {one}{end}", grouped(count as u64))
}

/// "a", "a and b", "a, b and c".
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => name.clone(),
        [names @ .., last] => format!("{} and {last}", names.join(", ")),
    }
}

fn one_or(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

impl Column<'_> {
    /// Its heading, or where it stands if it has none.
    pub fn called(&self) -> String {
        match self.heading.trim() {
            "" => format!("Column {}", self.column),
            heading => heading.to_owned(),
        }
    }
}

impl Sent {
    /// What goes to the service at this address.
    pub fn says(&self, to: &str) -> String {
        if self.texts == 0 {
            let more = self.later.at_most;
            let (more, go) = match more {
                Some(most) => (
                    format!("Up to {}", counted(most, "more question")),
                    one_or(most, "goes", "go"),
                ),
                None => ("More questions".to_owned(), "go"),
            };
            let such_as = self
                .next
                .as_ref()
                .map_or_else(String::new, |(build, name)| {
                    format!(", such as {name} on {build}")
                });
            return format!(
                "{more} about variants that were looked up {go} to {to}{such_as}. Nothing else of your table is sent."
            );
        }
        let kinds = [
            (self.genes, "gene"),
            (self.transcripts, "transcript"),
            (self.changes, "change"),
        ];
        let kinds = kinds.into_iter().filter(|(count, _)| *count > 0);
        let mut what: Vec<_> = kinds.map(|(count, one)| counted(count, one)).collect();
        if self.places > 0 {
            what.push(counted(self.places, "place") + " on a chromosome");
        }
        let such_as = self.names.first();
        let such_as = such_as.map_or_else(String::new, |name| format!(", such as {name}"));
        format!(
            "{} {} to {to}: {}{such_as}. Nothing else of your table is sent.",
            counted(self.texts, "variant"),
            one_or(self.texts, "goes", "go"),
            listed(&what),
        )
    }
}

impl Later {
    /// What can follow the first questions, if anything can.
    pub fn says(&self) -> Option<String> {
        let more = match self.at_most {
            Some(0) => return None,
            Some(most) => format!("up to {}", counted(most, "more question")),
            None => "more questions".to_owned(),
        };
        let follow = one_or(self.at_most.unwrap_or_default(), "follows", "follow");
        Some(format!(
            "Depending on the answers, {more} about the same variants {follow}."
        ))
    }
}

/// What to say about rows that the file hides.
pub fn hidden(rows: usize) -> Option<String> {
    let are = one_or(rows, "is", "are");
    (rows > 0).then(|| {
        format!(
            "{} that your file hides {are} looked up too.",
            counted(rows, "row")
        )
    })
}

impl Holds {
    /// What a column holds that isn't looked up, behind "It holds".
    pub fn says(self) -> &'static str {
        match self {
            Self::Dna => "DNA changes too, which aren’t looked up",
            Self::Protein => "protein changes, which are only compared",
            Self::Place => "places on a chromosome, which are only compared",
            Self::Open => "variants that are neither looked up nor compared",
        }
    }
}

impl OneTable<'_> {
    /// What a column is called here. If others have the same heading, it says which one it is.
    pub fn called(&self, column: &Column<'_>) -> String {
        let name = column.called();
        let used = self.columns.iter().map(|one| &one.column);
        let mut others = used.chain(&self.not_sent);
        if others.any(|other| other.number != column.number && other.called() == name) {
            return format!("{name} (column {})", column.column);
        }
        name
    }

    /// What of the table stays here, and what is only compared.
    pub fn stays(&self) -> Vec<String> {
        let mut says = Vec::new();
        let stay: Vec<_> = self.not_sent.iter().map(|one| self.called(one)).collect();
        if !stay.is_empty() {
            let (are, stay_in) = match stay.len() {
                1 => ("isn’t", "stays"),
                _ => ("aren’t", "stay"),
            };
            says.push(format!(
                "{} {are} sent, and {stay_in} in your table.",
                listed(&stay)
            ));
        }
        for one in self.columns.iter().filter(|one| !one.is_sent) {
            says.push(format!(
                "{} isn’t sent either, only compared with ClinVar’s answer here.",
                self.called(&one.column)
            ));
        }
        for holds in [Holds::Dna, Holds::Protein, Holds::Place, Holds::Open] {
            let these = self.left_out.iter().filter(|one| one.holds == holds);
            let these: Vec<_> = these.map(|one| self.called(&one.column)).collect();
            if !these.is_empty() {
                let hold = one_or(these.len(), "holds", "hold");
                says.push(format!("{} {hold} {}.", listed(&these), holds.says()));
            }
        }
        says
    }
}

/// What a person calls one of our columns.
pub fn heading(name: &str) -> &str {
    match name {
        "hgvs_read_as" => "Read as",
        "hgvs_gene" => "Gene",
        "hgvs_c" => "DNA change",
        "hgvs_p" => "Protein change",
        "hgvs_g" => "In the genome",
        "clinvar_id" => "ClinVar ID",
        "clinvar_class" => "ClinVar",
        "clinvar_stars" => "ClinVar stars",
        "clinvar_differs" => "Differs",
        "gnomad_frequency" => "How common",
        "hgvs_data" => "Data",
        other => other,
    }
}

impl Stage {
    /// What is asked about the variants once their names are read.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Service | Self::Names => return None,
            Self::Frequencies => "How common they are",
            Self::Transcripts | Self::Genes | Self::OtherTranscripts => {
                "The gene’s other transcripts"
            }
            Self::OtherBuild => "The other genome build",
        })
    }
}

/// What to say about rows about which not everything was asked.
pub fn open(rows: usize) -> Option<String> {
    let are = one_or(rows, "isn’t", "aren’t");
    (rows > 0).then(|| {
        format!(
            "{} {are} finished. If you save now, the file says so.",
            counted(rows, "row")
        )
    })
}
