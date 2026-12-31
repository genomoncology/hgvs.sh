//! What a page and a terminal say about a table, in the same words.

use super::super::super::grouped;
use super::super::{Holds, Stage, Use};
use super::Correction;
use super::plan::{Column, Later, OneTable, Plan, Sent};
use std::collections::BTreeMap;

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
    /// What the command says about star names before sending them.
    #[doc(hidden)]
    pub fn star_names_sent(&self) -> Option<String> {
        if self.star_names == 0 {
            return None;
        }
        let verb = one_or(self.star_names, "goes", "go");
        let what = counted(self.star_names, "star name");
        Some(format!("{what} {verb} to the service."))
    }

    /// What the command says about the numbers before sending them.
    #[doc(hidden)]
    pub fn numbers_sent(&self) -> Option<String> {
        if self.numbers == 0 {
            return None;
        }
        let verb = one_or(self.numbers, "goes", "go");
        let beside = if self.texts > self.changes + self.places + self.star_names {
            ""
        } else {
            one_or(self.numbers, " with its change", " with their changes")
        };
        let what = counted(self.numbers, "rs number");
        Some(format!("{what} {verb} to the service{beside}."))
    }

    /// What goes to the service at this address.
    pub fn says(&self, to: &str) -> String {
        if self.texts == 0 {
            let most = self.later.at_most;
            let (more, go) = (counted(most, "more question"), one_or(most, "goes", "go"));
            let such_as = self
                .next
                .as_ref()
                .map_or_else(String::new, |(build, name)| {
                    format!(", such as {name} on {build}")
                });
            return format!(
                "Up to {more} about variants that were looked up {go} to {to}{such_as}. Nothing else of your table is sent."
            );
        }
        let kinds = [
            (self.genes, "gene"),
            (self.transcripts, "transcript"),
            (self.changes, "change"),
            (self.star_names, "star name"),
            (self.numbers, "rs number"),
        ];
        let kinds = kinds.into_iter().filter(|(count, _)| *count > 0);
        let mut what: Vec<_> = kinds.map(|(count, one)| counted(count, one)).collect();
        if self.places > 0 {
            what.push(counted(self.places, "place") + " on a chromosome");
        }
        let such_as = self.names.first();
        let such_as = such_as.map_or_else(String::new, |name| format!(", such as {name}"));
        let too = if self.has_build {
            " The genome build goes too."
        } else {
            ""
        };
        format!(
            "{} {} to {to}: {}{such_as}.{too} Nothing else of your table is sent.",
            counted(self.texts, "variant"),
            one_or(self.texts, "goes", "go"),
            listed(&what),
        )
    }
}

impl Later {
    /// What can follow the first questions, if anything can.
    pub fn says(&self) -> Option<String> {
        let (more, follow) = (
            counted(self.at_most, "more question"),
            one_or(self.at_most, "follows", "follow"),
        );
        (self.at_most > 0).then(|| {
            format!("Depending on the answers, up to {more} about the same variants {follow}.")
        })
    }
}

impl Plan<'_> {
    /// What goes to the service at this address, and what can follow.
    pub fn says(&self, to: &str) -> Vec<String> {
        let sent = &self.to_send;
        let later = sent.later.says().filter(|_| sent.texts > 0);
        let all = [Some(sent.says(to)), later, hidden(self.hidden_rows)];
        all.into_iter().flatten().collect()
    }
}

/// What to say about rows that the file hides.
fn hidden(rows: usize) -> Option<String> {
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

    /// What each column that we know of is called, by its number.
    pub fn names(&self) -> BTreeMap<usize, String> {
        let used = self.columns.iter().map(|one| &one.column);
        let known = used.chain(&self.not_sent);
        known.map(|one| (one.number, self.called(one))).collect()
    }

    /// What of the table stays here, and what is only compared: the columns, and what is so.
    pub fn stays(&self) -> Vec<(String, String)> {
        let mut says = Vec::new();
        let stay: Vec<_> = self.not_sent.iter().map(|one| self.called(one)).collect();
        if !stay.is_empty() {
            let (are, stay_in) = match stay.len() {
                1 => ("isn’t", "stays"),
                _ => ("aren’t", "stay"),
            };
            let what = format!("{are} sent, and {stay_in} in your table.");
            says.push((listed(&stay), what));
        }
        for one in &self.columns {
            let what = match one.of {
                Use::Class => "isn’t sent either, only compared with ClinVar’s answer here.",
                Use::Build => "names the genome build, which goes with your variants.",
                Use::Checked => "isn’t sent, only checked here.",
                _ => continue,
            };
            says.push((self.called(&one.column), what.to_owned()));
        }
        for holds in [Holds::Dna, Holds::Protein, Holds::Place, Holds::Open] {
            let these = self.left_out.iter().filter(|one| one.holds == holds);
            let these: Vec<_> = these.map(|one| self.called(&one.column)).collect();
            if !these.is_empty() {
                let hold = one_or(these.len(), "holds", "hold");
                says.push((listed(&these), format!("{hold} {}.", holds.says())));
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
            Self::OtherBuild => "The other genome build",
        })
    }
}

/// What a file with the corrections of this sheet has of them all, and what it hasn't.
pub(super) fn left_out(all: &[Correction], here: Option<&str>) -> Vec<String> {
    let left = all.iter().filter(|one| !one.is_saved);
    let (rows, others): (Vec<_>, Vec<_>) = left.partition(|one| one.sheet.as_deref() == here);
    let mut sheets: Vec<_> = others.iter().filter_map(|one| one.sheet.clone()).collect();
    sheets.dedup();
    let rows: Vec<_> = rows.iter().map(|one| grouped(one.row as u64)).collect();
    let has_some = all.iter().any(|one| one.is_saved);
    let elsewhere = (!sheets.is_empty()).then(|| match here.filter(|_| has_some) {
        Some(here) => format!(
            "Holds the corrections of {here}. Those of {} aren’t in it.",
            listed(&sheets)
        ),
        None => format!("The corrections of {} aren’t in the file.", listed(&sheets)),
    });
    let outside = match rows.as_slice() {
        [] => None,
        [row] => Some(format!(
            "The correction of row {row} isn’t in the file, because the row isn’t part of the table now."
        )),
        rows => Some(format!(
            "The corrections of rows {} aren’t in the file, because these rows aren’t part of the table now.",
            listed(rows)
        )),
    };
    elsewhere.into_iter().chain(outside).collect()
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
