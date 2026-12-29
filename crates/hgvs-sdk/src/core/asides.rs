//! Sentences about a reading, a transcript or a ClinVar record.

use super::{AnnotationResult, ClinVar, ReadAs, SearchResult, TranscriptName, optional};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How the service calls a place where the genome has other bases than the transcript.
pub(super) const OTHER_BASES: &str = "other_bases";

/// Another place that a position without its genome build can mean. The same number on the other build
/// has the written bases too, and nothing in the text says which build is meant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SameNumber {
    /// The other build.
    pub assembly: String,
    /// The change at that number on the other build.
    pub hgvs_g: String,
    /// Its gene there. Left out where no default transcript lies there.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub gene: Option<String>,
    /// Its name on that gene's default transcript.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub hgvs_c: Option<String>,
    /// The same as a sentence.
    pub message: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// What to know about a name on a transcript.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NameNote {
    /// Its kind. `other_bases` means that the genome has other bases there than the transcript, so a
    /// paper can have another name for the change.
    pub code: String,
    /// The same as a sentence.
    pub message: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Submissions filed under inherited disease with somatic as their only stated origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SomaticOnly {
    /// Submissions from tumors alone.
    pub count: u32,
    /// All submissions filed under inherited disease for this record.
    pub total: u32,
    /// The service's wording, including the counts.
    pub message: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

pub(super) fn splice_site(bases: u64) -> String {
    let unit = if bases == 1 { "base" } else { "bases" };
    format!("{bases} {unit} from a splice site, so it may affect splicing.")
}

pub(super) fn renamed(gene: &str, today: &str) -> String {
    format!("{gene} is {today} today.")
}

impl TranscriptName {
    /// Qualifications that belong to this transcript alone.
    pub fn warnings(&self) -> impl Iterator<Item = String> {
        self.gene_today
            .iter()
            .map(|today| renamed(&self.gene, today))
            .chain(self.from_splice_site.map(splice_site))
    }
}

impl ClinVar {
    fn tumor_warnings(&self) -> impl Iterator<Item = (std::num::NonZeroU64, &str)> {
        let records = match self {
            Self::Records { records, .. } => records.as_slice(),
            Self::Empty { .. } => &[],
        };
        records
            .iter()
            .filter_map(|r| Some((r.variant_id, r.somatic_only.as_ref()?.message.as_str())))
    }

    /// Identify the record even when a single table cell holds several classifications.
    pub(super) fn tumor_notes(&self) -> impl Iterator<Item = String> {
        self.tumor_warnings()
            .map(|(id, message)| format!("ClinVar {id}: {message}"))
    }
}

/// Keep the first occurrence of each nonempty sentence, in service order.
pub(super) fn once(sentences: &[String]) -> Vec<&str> {
    let mut seen = std::collections::BTreeSet::new();
    sentences
        .iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty() && seen.insert(*s))
        .collect()
}

impl AnnotationResult {
    /// Warnings about one allele, shared by all its transcript lines.
    pub(crate) fn allele_warnings(&self) -> String {
        let tumors = self.clinvar.iter().flat_map(ClinVar::tumor_warnings);
        let mut notes: Vec<_> = tumors.map(|(_, text)| text.to_owned()).collect();
        notes.extend(self.clinvar.iter().flat_map(ClinVar::listed_in_full));
        notes.extend(
            self.names
                .iter()
                .flatten()
                .flat_map(TranscriptName::warnings),
        );
        once(&notes).join(" ")
    }

    /// The sentences that the service adds to this answer, each once. If one is true of several
    /// transcripts, it names the first, and the others stand behind it.
    pub fn notes(&self) -> Vec<String> {
        let mut said: Vec<(&NameNote, Vec<&str>)> = Vec::new();
        for name in self.names.iter().flatten() {
            let Some(note) = &name.note else { continue };
            match said.iter_mut().find(|(first, _)| first.code == note.code) {
                Some((_, others)) => others.push(&name.transcript),
                None => said.push((note, Vec::new())),
            }
        }
        let said = said.into_iter().map(|(note, others)| match &*others {
            [] => note.message.clone(),
            [only] => format!("{} The same for {only}.", note.message),
            [rest @ .., last] => format!(
                "{} The same for {} and {last}.",
                note.message,
                rest.join(", ")
            ),
        });
        let number = self.same_number_on_other_build.iter();
        let number = number.map(|there| there.message.clone());
        ReadAs::notes(self.read_as.as_deref(), number.chain(said)).collect()
    }

    /// The same for a table. What ClinVar lists under a name of the change stands here too, because the
    /// change's own record can fill the cells for ClinVar.
    pub fn notes_for_table(&self) -> Vec<String> {
        let listed = self.clinvar.iter().flat_map(ClinVar::listed_in_full);
        let place = self.clinvar.as_ref().and_then(ClinVar::at_place);
        listed
            .chain(place.map(|place| place.message.clone()))
            .chain(self.notes())
            .chain(self.clinvar.iter().flat_map(ClinVar::tumor_notes))
            .collect()
    }

    /// Make this the answer to a row of a file, which was sent in other words. A file's header names
    /// its build, and its output says nothing in sentences.
    pub fn answer_row(&mut self, row: &str) {
        row.clone_into(&mut self.input);
        self.read_as = None;
        self.same_number_on_other_build = None;
        for name in self.names.iter_mut().flatten() {
            name.note = None;
        }
    }
}

impl SearchResult {
    /// The sentences that the service adds to this answer, as a table gives them. It has no other
    /// column for why a transcript has no name.
    pub(super) fn notes(&self) -> Vec<String> {
        let names = self.names.iter().flatten();
        let unnamed = names.filter_map(|name| name.error.as_ref());
        let unnamed = unnamed.filter(|error| error.code == OTHER_BASES);
        let said = self
            .record()
            .map_or_else(Vec::new, |record| record.notes_for_table());
        let read = self.said().into_iter().flatten().map(str::to_owned);
        read.chain(said)
            .chain(unnamed.map(|error| error.message.clone()))
            .collect()
    }
}
