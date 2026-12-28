//! What a lookup adds to a viewer's table, in the words of the website.

use super::in_file::{NOTHING, capital, grouped};
use super::present::{
    NO_ANSWER, NO_RECORD, NONE_FOUND, REFUSED, SKIPPED, Variant, WAITING, WHY,
    format_share_percent, name as word,
};
use super::session::Capabilities;
use super::{Cell, Shown, State};

/// The columns that need a lookup, in the website's order: those that say whether a row matters,
/// and the others.
pub(super) const FIRST: &[&str] = &[
    "gene",
    "hgvs_c",
    "protein",
    "clinvar",
    "gnomad_any_group_af",
    "consequence",
];
pub(super) const OTHERS: &[&str] = &[
    "clinvar_stars",
    "clinvar_tumor",
    "clinvar_tumor_use",
    "clinvar_id",
    "gnomad_af",
    "gnomad_left_out_af",
    "gnomad_hom",
    "gnomad_hemi",
    "transcript",
    "hgvs_g",
];
/// What some of these need beside them.
const BESIDE: &[&str] = &["clinvar_tumor_stars", "gnomad", "gnomad_any_group"];

/// Whether the service has something for this column.
pub(super) fn is_offered(name: &str, service: &Capabilities) -> bool {
    !name.starts_with("gnomad") || service.gnomad && (name != "gnomad_hemi" || service.hemizygotes)
}

/// The columns of the reader's own table that hold all of this.
pub fn read_columns(service: &Capabilities) -> impl Iterator<Item = &'static str> {
    let all = FIRST.iter().chain(OTHERS).chain(BESIDE).copied();
    all.filter(|name| is_offered(name, service))
}

/// The protein or the coding change without its transcript.
pub(super) fn change(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, change)| change)
}

/// A consequence such as `five_prime_utr`.
pub(super) fn effect(text: &str) -> String {
    let text = match text {
        "five_prime_utr" => "5′ UTR",
        "three_prime_utr" => "3′ UTR",
        _ => text,
    };
    capital(&text.replace('_', " "))
}

fn percent(text: &str) -> String {
    text.parse()
        .map_or_else(|_| text.to_owned(), format_share_percent)
}

/// One result of the reader with its lookup.
#[derive(Clone, Copy, Debug)]
pub struct Looked<'a> {
    /// The result.
    pub shown: &'a Shown,
    /// The names of its cells.
    pub header: &'a [String],
    /// Whether the service can tell that ClinVar has no record.
    pub has_names: bool,
}

impl<'a> Looked<'a> {
    /// The cell of the line that a row shows: the first that the filter means, or else the first.
    fn cell(&self, column: &str) -> Option<&'a Cell> {
        let answers = self.shown.answers.iter().flatten();
        let line = answers.take_while(|answer| **answer != "yes").count();
        let lines = &self.shown.lines;
        let line = lines.get(line).or_else(|| lines.first())?;
        let place = self.header.iter().position(|name| name == column)?;
        line.get(place)
    }

    fn text(&self, column: &str) -> &'a str {
        match self.cell(column) {
            Some(Cell::Text(text)) => text,
            _ => "",
        }
    }

    /// Why nothing is there, unless the service answered.
    pub fn why_not(&self) -> Option<&'static str> {
        let Some(Cell::Without { state, .. }) = self.cell("clinvar") else {
            return None;
        };
        match state {
            State::Waiting => Some(WAITING),
            State::Refused => Some(REFUSED),
            State::Failed => Some(NO_ANSWER),
            State::Skipped => Some(SKIPPED),
            State::None | State::Unknown => None,
        }
    }

    /// The same for an opened row, with the reason in the words of the website.
    pub fn why(&self) -> String {
        match self.cell("clinvar") {
            Some(Cell::Without {
                state: State::Skipped,
                reason: Some(reason),
            }) => match word(WHY, reason) {
                Some(why) => format!("{SKIPPED}: {why}."),
                None => format!("{SKIPPED}: {reason}."),
            },
            Some(Cell::Without {
                reason: Some(reason),
                ..
            }) => reason.clone(),
            _ => self.why_not().unwrap_or(NOTHING).to_owned(),
        }
    }

    /// Whether the answer is still to come.
    pub fn is_waiting(&self) -> bool {
        self.why_not() == Some(WAITING)
    }

    /// What stands in this column. `bases` is the change as the file has it.
    pub(super) fn says(&self, column: &str, bases: &str) -> String {
        if column == "hgvs_c" {
            return match self.text(column) {
                "" => bases.to_owned(),
                name => change(name).to_owned(),
            };
        }
        if let Some(why) = self.why_not() {
            return if column == "clinvar" { why } else { NOTHING }.to_owned();
        }
        if column == "gnomad_any_group_af" {
            return self.frequency();
        }
        if let Some(Cell::Without { reason, .. }) = self.cell(column) {
            let none = if self.has_names {
                NO_RECORD
            } else {
                NONE_FOUND
            };
            return match (column, reason) {
                ("clinvar", Some(reason)) => reason.clone(),
                ("clinvar", None) => none.to_owned(),
                _ => NOTHING.to_owned(),
            };
        }
        let text = self.text(column);
        if text.is_empty() {
            return NOTHING.to_owned();
        }
        match column {
            "gene" => match self.shown.lines.len() {
                0 | 1 => text.to_owned(),
                lines => format!("{text} +{}", lines - 1),
            },
            "protein" => change(text).to_owned(),
            "consequence" => effect(text),
            "clinvar_stars" => {
                let stars = text.split(['&', '|']).filter(|count| !count.is_empty());
                let stars = stars.map(|count| format!("{count} of 4"));
                stars.collect::<Vec<_>>().join(", ")
            }
            "clinvar_tumor" | "clinvar_tumor_use" => capital(&text.replace(['&', '|'], ", ")),
            "gnomad_af" | "gnomad_left_out_af" => percent(text),
            "gnomad_hom" | "gnomad_hemi" => grouped(text),
            _ => text.to_owned(),
        }
    }

    /// The one number for how common the variant is.
    fn frequency(&self) -> String {
        let answer = self.text("gnomad");
        if answer.is_empty() {
            return NOTHING.to_owned();
        }
        let group = self.text("gnomad_any_group");
        Variant {
            gnomad: serde_json::from_value(answer.into()).ok(),
            any_group_af: self.text("gnomad_any_group_af").parse().ok(),
            any_group: (!group.is_empty()).then(|| group.to_owned()),
            ..Variant::default()
        }
        .common()
    }
}
