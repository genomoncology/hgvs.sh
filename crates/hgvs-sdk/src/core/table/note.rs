//! What a row says about its answer, with a code for each reason, so that a page can group them.

use super::reading::OLDER;

/// Why a note stands in a row. The sentence says it with the names of the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    /// Nothing names a gene or a transcript.
    NoGene,
    /// The table names no transcript that can be asked for, so the gene's default one was taken.
    DefaultTranscript,
    /// The same name can mean another place on another transcript of the gene.
    OtherTranscript,
    /// A column that seems to hold genes wasn't read.
    GeneColumn,
    /// The columns or the headings of the table aren't known.
    Columns,
    /// The change stands above the headings.
    AboveHeadings,
    /// Something speaks for another genome build, or nothing for this one.
    Build,
    /// The name of a gene isn't an official one.
    UnknownGene,
    /// The row names several genes, or the answer is in another one.
    OtherGene,
    /// The cell holds no change that can be read.
    NoChange,
    /// A sign that nobody sees can change the meaning.
    HiddenSign,
    /// Some of the text is raised or lowered.
    RaisedText,
    /// A word beside the change wasn't read.
    UnreadWord,
    /// The change stands in another column than those of its table.
    OtherColumn,
    /// The DNA and the protein change stand in each other's column.
    Swapped,
    /// The gene or the transcript is from a row above.
    FromAbove,
    /// A part of what the table says couldn't be compared with the answer.
    NotCompared,
    /// The table gives another place in the genome than the answer has.
    OtherPlace,
    /// Only the protein change is known, and several DNA changes can give it.
    OnlyProtein,
    /// The change is on a chromosome, and nothing says which one.
    NoChromosome,
    /// The bases aren't those of the reference.
    WrongBases,
    /// The service doesn't have the transcript.
    NoTranscript,
    /// The service refuses the name for another reason, which it gives.
    Refused,
    /// ClinVar knows the variant by another name, or another variant by this one. What the service says
    /// about how it read the name stands here too.
    AnotherName,
    /// A qualification about the record or transcript, independent of the comparison.
    Qualification,
    /// ClinVar has the variant only together with others, or as a haplotype.
    NoOwnRecord,
    /// The genome has other bases there than the transcript, so a paper can have another name for the
    /// change, or the change has none on this transcript.
    OtherBases,
    /// The protein change isn't the answer's, or it is that of another transcript than the gene's
    /// default one.
    OtherProtein,
    /// By today's numbers the name means something else.
    OldNumbers,
    /// The service failed on this one.
    ServiceFailed,
    /// The answer is of a kind that this program doesn't know.
    NewerService,
    /// It wasn't asked yet, or not all of it.
    NotAsked,
    /// A person wrote another text for this row.
    Corrected,
}

/// Which choice for the whole table can settle a reason for all of its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Settles {
    /// The gene or the transcript of the table.
    On,
    /// The genome build of the table.
    Assembly,
    /// The columns of the table.
    Columns,
    /// The row of its headings.
    HeaderRow,
}

impl Settles {
    /// The name of the choice.
    pub fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Assembly => "assembly",
            Self::Columns => "columns",
            Self::HeaderRow => "headerRow",
        }
    }
}

impl Reason {
    /// Every reason. Those that one choice can settle for a whole table come first.
    pub const ALL: [Self; 33] = [
        Self::NoGene,
        Self::DefaultTranscript,
        Self::OtherTranscript,
        Self::GeneColumn,
        Self::Columns,
        Self::AboveHeadings,
        Self::Build,
        Self::NoTranscript,
        Self::UnknownGene,
        Self::OtherGene,
        Self::NoChange,
        Self::HiddenSign,
        Self::RaisedText,
        Self::UnreadWord,
        Self::OtherColumn,
        Self::Swapped,
        Self::FromAbove,
        Self::NotCompared,
        Self::OtherPlace,
        Self::OnlyProtein,
        Self::NoChromosome,
        Self::WrongBases,
        Self::Refused,
        Self::AnotherName,
        Self::Qualification,
        Self::NoOwnRecord,
        Self::OtherBases,
        Self::OtherProtein,
        Self::OldNumbers,
        Self::ServiceFailed,
        Self::NewerService,
        Self::NotAsked,
        Self::Corrected,
    ];

    /// The code. It never changes for a reason that is there.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoGene => "no_gene",
            Self::DefaultTranscript => "default_transcript",
            Self::OtherTranscript => "other_transcript",
            Self::GeneColumn => "gene_column",
            Self::Columns => "columns",
            Self::AboveHeadings => "above_headings",
            Self::Build => "build",
            Self::UnknownGene => "unknown_gene",
            Self::OtherGene => "other_gene",
            Self::NoChange => "no_change",
            Self::HiddenSign => "hidden_sign",
            Self::RaisedText => "raised_text",
            Self::UnreadWord => "unread_word",
            Self::OtherColumn => "other_column",
            Self::Swapped => "swapped",
            Self::FromAbove => "from_above",
            Self::NotCompared => "not_compared",
            Self::OtherPlace => "other_place",
            Self::OnlyProtein => "only_protein",
            Self::NoChromosome => "no_chromosome",
            Self::WrongBases => "wrong_bases",
            Self::NoTranscript => "no_transcript",
            Self::Refused => "refused",
            Self::AnotherName => "another_name",
            Self::Qualification => "qualification",
            Self::NoOwnRecord => "no_own_record",
            Self::OtherBases => "other_bases",
            Self::OtherProtein => "other_protein",
            Self::OldNumbers => "old_numbers",
            Self::ServiceFailed => "service_failed",
            Self::NewerService => "newer_service",
            Self::NotAsked => "not_asked",
            Self::Corrected => "corrected",
        }
    }

    /// The reason with this code.
    pub fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code)
    }

    /// What a person can say once for the whole table, so that no row has this reason any more.
    pub fn settled_by(self) -> Option<Settles> {
        match self {
            Self::NoGene | Self::DefaultTranscript | Self::OtherTranscript => Some(Settles::On),
            Self::GeneColumn | Self::Columns => Some(Settles::Columns),
            Self::AboveHeadings => Some(Settles::HeaderRow),
            Self::Build | Self::NoTranscript => Some(Settles::Assembly),
            _ => None,
        }
    }
}

impl Reason {
    /// Whether that choice can still help a table on this genome build. The older versions of the
    /// transcripts are all on one of the two.
    pub(super) fn helps_on(self, build: &str) -> bool {
        self != Self::NoTranscript || build != OLDER
    }
}

/// One sentence about a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Its code.
    pub reason: Reason,
    /// The sentence.
    pub text: String,
    /// Whether a person has to look at the row because of it.
    pub is_doubt: bool,
    /// The column beside the change that it is about, counted from 0. What a table's line says about
    /// marked rows goes by it.
    pub(super) column: Option<usize>,
}

impl Note {
    pub(super) fn sentence(mut text: String) -> String {
        text.truncate(text.trim_end().trim_end_matches('.').len());
        if !text.is_empty() {
            text.push('.');
        }
        text
    }

    /// Something to know, which speaks against nothing.
    pub(super) fn says(reason: Reason, text: impl Into<String>) -> Self {
        Self {
            reason,
            text: Self::sentence(text.into()),
            is_doubt: false,
            column: None,
        }
    }

    /// The same, about what another column holds.
    pub(super) fn on(self, column: usize) -> Self {
        Self {
            column: Some(column),
            ..self
        }
    }

    /// Something that speaks against the answer, or says why there is none.
    pub(super) fn doubt(reason: Reason, text: impl Into<String>) -> Self {
        Self {
            is_doubt: true,
            ..Self::says(reason, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Reason;
    use std::collections::BTreeSet;

    #[test]
    fn each_reason_is_listed_once_with_a_code_of_its_own() {
        let codes: BTreeSet<_> = Reason::ALL.iter().map(|reason| reason.code()).collect();
        assert_eq!(codes.len(), Reason::ALL.len());
        for reason in Reason::ALL {
            assert_eq!(Reason::of(reason.code()), Some(reason));
        }
        let settled = Reason::ALL.map(|reason| reason.settled_by().is_some());
        let first = settled.iter().take_while(|is_settled| **is_settled).count();
        assert!(settled.iter().skip(first).all(|is_settled| !is_settled));
    }
}
