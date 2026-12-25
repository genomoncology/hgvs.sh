//! What the service adds to an answer in a sentence of its own: that a number is another place on the
//! other genome build, and that a transcript has other bases than the genome.

use super::{AnnotationResult, ClinVar, SearchResult, optional};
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

impl AnnotationResult {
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
        number.chain(said).collect()
    }

    /// The same for a table. What ClinVar lists under a name of the change stands here too, because the
    /// change's own record can fill the cells for ClinVar.
    pub fn notes_for_table(&self) -> Vec<String> {
        let listed = self.clinvar.iter().flat_map(ClinVar::listed_in_full);
        listed.chain(self.notes()).collect()
    }

    /// Make this the answer to a row of a file, which was sent in other words. A file's header names
    /// its build, and its output says nothing in sentences.
    pub fn answer_row(&mut self, row: &str) {
        row.clone_into(&mut self.input);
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
