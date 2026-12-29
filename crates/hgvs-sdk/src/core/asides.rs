//! What must travel with an answer: each sentence and flag that the service puts beside one, in a fixed
//! order. Every way out writes this list. Where one shows a field in a place of its own, or has no room
//! for it, [`Way::apart`] says so. Everything else it writes as a sentence, so nothing is lost silently.

use super::{
    AlsoListed, AnnotationResult, CToGResult, Candidates, ClinVar, ClinVarRecord, DnaChange,
    GToCResult, Gnomad, NormalizeResult, NumberedVariant, OtherPlace, OtherPlaces,
    ProteinProjectionResult, ReadAs, SearchKind, SearchResult, TranscriptName, ValidationResult,
    optional,
};
use super::{
    ClinVarClassification, cells,
    vcf::{inherited, tumor},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// What a sentence does to the answer beside it. They are said in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    /// The question holds something that isn't so for this answer.
    Contradiction,
    /// The answer may be another one, or mean less than it seems to.
    Doubt,
    /// The question was read in other words than it was typed.
    Correction,
    /// Something was not compared, or isn't in the answer.
    LeftOut,
    /// What else is known about it.
    Information,
}

/// A way out of the client for an answer.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The text of `annotate`, `transcripts` and `search`.
    Text,
    /// What stands beside the one name of `g-to-c`, `c-to-g`, `c-to-p`, `normalize` and `validate`.
    Name,
    /// The table of `annotate`, and an annotation in R.
    Table,
    /// The rows of a search, in the command's table and in R.
    Rows,
    /// The opened row of a VCF.
    Viewer,
    /// The note of a row that `table` checked.
    Checked,
    /// An allele of a file: `warnings` in its table and in JSON Lines, and `HGVS_warnings` in a VCF.
    File,
}

/// Why a way out writes no sentence about a field.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apart {
    /// It shows the field there.
    Own(&'static str),
    /// It has no room for it, and this is why.
    NoRoom(&'static str),
}

impl Way {
    /// What this way out does with a field instead of writing a sentence about it.
    #[doc(hidden)]
    pub fn apart(self, field: &str) -> Option<Apart> {
        use Apart::{NoRoom, Own};
        let (part, rest) = field.split_once('.').unwrap_or((field, ""));
        Some(match (self, part, rest) {
            (Self::Text, "clinvar", _) => Own("the line on the ClinVar record"),
            (Self::Text, "names", "note") => return None,
            (Self::Text, "names" | "changes" | "variants" | "genes_without_canonical", _) => {
                Own("the line on the transcript or the change")
            }
            (Self::Table | Self::Rows, "clinvar", "only_together" | "as_haplotype") => {
                Own("the column clinvar.status")
            }
            (Self::Text, "gnomad", "reason" | "warnings") => Own("the line on gnomAD"),
            (Self::Table, "names", "error")
            | (Self::Table, "genes_without_canonical", _)
            | (Self::Table, "gnomad", "reason" | "warnings") => Own("a column"),
            (Self::Rows, "read_as", "said" | "numbers_beside" | "older_count")
            | (
                Self::Rows,
                "read_as",
                "number_above_todays" | "gene_name" | "by_todays_rules" | "x_read_as_stop",
            ) => return None,
            (Self::Rows, "read_as" | "canonical_has" | "also_listed" | "unclear", _)
            | (Self::Rows, "changes", "error") => Own("a column"),
            (Self::Rows, "answer", _) => NoRoom("a table lists every candidate and marks none"),
            (Self::Table, "summary" | "nothing_found" | "not_held", _) => {
                NoRoom("a table has a row for each transcript, and asks for no summary")
            }
            (Self::Viewer, "summary" | "nothing_found" | "not_held", _) => {
                NoRoom("an opened row shows the evidence itself, and asks for no summary")
            }
            (Self::File, "summary" | "nothing_found" | "not_held", _) => {
                NoRoom("a file has a value for each part, and asks for no summary")
            }
            (Self::Viewer | Self::File, "same_number_on_other_build", _) => {
                NoRoom("a file names its genome build, and each row is sent with it")
            }
            (Self::Viewer | Self::File, "read_as", _) => {
                NoRoom("a row is looked up by its place and bases, so no name was read")
            }
            (Self::File, "clinvar", "only_together" | "as_haplotype") => {
                Own("clinvar.status, which is HGVS_clinvar_status in a VCF")
            }
            (Self::File, "gnomad", "reason") => Own("gnomad.status, which says not_covered"),
            (Self::Checked, "read_as", "chose_default_transcript") => {
                Own("the sentence on the transcript that the table names")
            }
            (Self::Checked, "same_number_on_other_build", _) => {
                NoRoom("all rows of a table together decide its genome build")
            }
            (Self::Checked, "summary" | "nothing_found" | "not_held", _) => {
                NoRoom("a row has a column for each part, and asks for no summary")
            }
            (Self::Checked, "genes_without_canonical", _) => {
                NoRoom("a row is about one transcript, and says why it is that one")
            }
            (Self::File, "genes_without_canonical", _) => {
                NoRoom("the table of a file says `no default transcript` where no name stands")
            }
            (Self::Checked, "answer", _) => NoRoom("a row never picks one of several changes"),
            (Self::Checked, "combinations" | "variants", _) => {
                NoRoom("a number alone isn't looked up, and a row says so")
            }
            (Self::Viewer, "clinvar" | "names" | "gnomad", _) => Own("the opened row"),
            (
                Self::Name,
                "matching_assembly" | "matching_name" | "meaning" | "here" | "near"
                | "other_strand",
                _,
            ) => NoRoom("another question to ask, which --json holds"),
            _ => return None,
        })
    }
}

/// One sentence beside an answer.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aside<'a> {
    pub(super) kind: Kind,
    /// The field that says it, by its path in an answer.
    pub(super) field: String,
    /// The other fields that say the same, whose own words were left out.
    pub(super) also: Vec<String>,
    /// The service's code for it, if it has one.
    pub(super) code: &'a str,
    /// The sentence.
    pub text: String,
    /// What ClinVar says about the other variant that the sentence names.
    pub clinvar: Option<&'a ClinVar>,
}

impl Aside<'_> {
    /// Every field that says it. What follows for the answer depends on them and never on the words.
    pub(super) fn fields(&self) -> impl Iterator<Item = &str> {
        let also = self.also.iter().map(String::as_str);
        std::iter::once(&*self.field).chain(also)
    }
}

/// The sentences about one answer for one way out.
struct Asides<'a> {
    way: Way,
    said: Vec<Aside<'a>>,
    /// What this way out shows in a place of its own, so that no other field repeats it.
    apart: Vec<String>,
    /// The service's own sentences about how it read the name.
    service: Vec<&'a str>,
    /// How the name was read, as the parts of one line. Only the text of a search has it.
    line: Option<Vec<String>>,
}

impl<'a> Asides<'a> {
    fn new(way: Way) -> Self {
        Self {
            way,
            said: Vec::new(),
            apart: Vec::new(),
            service: Vec::new(),
            line: None,
        }
    }

    fn say(&mut self, kind: Kind, field: &str, text: impl Into<String>) {
        self.say_with(kind, field, text, None);
    }

    fn say_with(
        &mut self,
        kind: Kind,
        field: &str,
        text: impl Into<String>,
        clinvar: Option<&'a ClinVar>,
    ) {
        let text = text.into();
        if self.way.apart(field).is_some() {
            self.apart.push(text);
        } else {
            self.said.push(Aside {
                kind,
                field: field.to_owned(),
                also: Vec::new(),
                code: "",
                text,
                clinvar,
            });
        }
    }

    /// Say it with the service's code for it.
    fn say_coded(&mut self, kind: Kind, field: &str, code: &'a str, text: &str) {
        let before = self.said.len();
        self.say(kind, field, text);
        if let Some(said) = self.said.get_mut(before) {
            said.code = code;
        }
    }

    /// Say it unless one sentence of the service names all of these. That one stands for the field then.
    fn say_unless(&mut self, names: &[&str], kind: Kind, field: &str, text: String) {
        let covers = |said: &&str| names.iter().all(|name| has_whole(said, name));
        let Some(covering) = self.service.iter().copied().find(covers) else {
            return self.say(kind, field, text);
        };
        let mut said = self.said.iter_mut();
        if let Some(said) = said.find(|one| one.text == covering) {
            said.also.push(field.to_owned());
        }
    }

    /// Say it on the line about the reading. Where there is no such line it's a sentence, in these words
    /// or in the same ones.
    fn say_on_line(
        &mut self,
        names: &[&str],
        (kind, field): (Kind, &str),
        text: &str,
        sentence: Option<String>,
    ) {
        if let Some(line) = &mut self.line {
            line.push(text.to_owned());
        } else {
            let (first, rest) = text.split_at_checked(1).unwrap_or(("", text));
            let same = || {
                // `p.V640E` is a name.
                let is_name = rest.starts_with('.');
                let first = if is_name {
                    first.to_owned()
                } else {
                    first.to_ascii_uppercase()
                };
                format!("{first}{rest}.")
            };
            self.say_unless(names, kind, field, sentence.unwrap_or_else(same));
        }
    }

    /// Each sentence once, in the fixed order, with every field that says it. Within a kind the
    /// service's own order stays.
    fn list(mut self) -> Vec<Aside<'a>> {
        self.said.sort_by_key(|one| one.kind);
        let mut once: Vec<Aside<'a>> = Vec::new();
        for one in self.said {
            if one.text.trim().is_empty() || self.apart.contains(&one.text) {
                continue;
            }
            match once.iter_mut().find(|other| other.text == one.text) {
                Some(same) => same.also.extend(one.fields().map(str::to_owned)),
                None => once.push(one),
            }
        }
        once
    }

    fn texts(self) -> Vec<String> {
        self.list().into_iter().map(|one| one.text).collect()
    }
}

/// Whether a text has this name as a whole: `rs1219` isn't in `rs121913529`.
fn has_whole(text: &str, name: &str) -> bool {
    let goes_on = |c: char| c.is_ascii_alphanumeric() || "_:>*?+-=".contains(c);
    let parts: Vec<_> = text.split(name).collect();
    parts.windows(2).any(|parts| {
        let [before, after] = parts else { return false };
        // A point can end a sentence, and then no name goes on behind it.
        let before = before.strip_suffix('.').unwrap_or(before);
        let after = after.strip_prefix('.').unwrap_or(after);
        !before.ends_with(goes_on) && !after.starts_with(goes_on)
    })
}

fn word<'a>(more: &'a Map<String, Value>, field: &str) -> Option<&'a str> {
    more.get(field)?.as_str()
}

/// The sentence in the `note` that some answers have.
fn note(more: &Map<String, Value>) -> Option<&str> {
    word(more.get("note")?.as_object()?, "message")
}

fn words(value: Option<&Value>) -> Vec<&str> {
    let list = value.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).collect()
}

/// `A`, `A and B` or `A, B and C`.
fn listed(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, first)) if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// The numbers in a text that ClinVar doesn't give the answer, each with the changes that it does give
/// them. There is none for a number that it doesn't have.
fn numbers_beside(more: &Map<String, Value>) -> Vec<(&str, Vec<&str>)> {
    let list = more.get("numbers_beside").and_then(Value::as_array);
    let list = list.into_iter().flatten();
    list.filter_map(|one| Some((one.get("number")?.as_str()?, words(one.get("listed_for")))))
        .collect()
}

/// How the service read a name in other words than today's, by the fields that say so.
fn say_rules<'a>(prefix: &str, more: &'a Map<String, Value>, out: &mut Asides<'a>) {
    for (number, others) in numbers_beside(more) {
        let (kind, text) = if others.is_empty() {
            let text = "so it wasn't compared with this change.";
            (
                Kind::Doubt,
                format!("ClinVar doesn't hold {number}, {text}"),
            )
        } else {
            let others = listed(&others);
            let text = format!("ClinVar lists {number} for {others}, not for this change.");
            (Kind::Contradiction, text)
        };
        out.say_unless(&[number], kind, &format!("{prefix}numbers_beside"), text);
    }
    let field = format!("{prefix}gene_name");
    if let Some(name) = more.get("gene_name").and_then(Value::as_object)
        && let (Some(typed), Some(today)) = (word(name, "typed"), word(name, "today"))
    {
        if !typed.eq_ignore_ascii_case(today) {
            let text = renamed(typed, today);
            out.say_unless(&[typed, today], Kind::Correction, &field, text);
        }
        for (part, whose, is) in [
            ("also_of", typed, "is also"),
            ("once_of", today, "was once"),
        ] {
            let others = words(name.get(part));
            if !others.is_empty() {
                let text = format!("{whose} {is} a name of {}.", listed(&others));
                let names = [&[whose], &*others].concat();
                out.say_unless(&names, Kind::Correction, &field, text);
            }
        }
    }
    if let Some(name) = word(more, "by_todays_rules") {
        let text = format!("By today's rules this is {name}.");
        let field = format!("{prefix}by_todays_rules");
        out.say_unless(&[name], Kind::Correction, &field, text);
    }
    if more.get("x_read_as_stop") == Some(&Value::Bool(true)) {
        let field = format!("{prefix}x_read_as_stop");
        out.say(Kind::Correction, &field, "X was read as a stop.");
    }
}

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

/// What a client says where a service without ClinVar's list of names has no record.
pub(super) const NO_RECORD_FOUND: &str = "We found no record of this change. This service doesn't have ClinVar's list of names, so there may be one.";

/// What gnomAD itself says against a frequency, by the names that it gives its doubts.
pub(super) fn quality_warning(names: &[&str]) -> String {
    format!("gnomAD's quality warning: {}", names.join(", "))
}

impl Gnomad {
    /// What to know about the frequency.
    fn say(&self, out: &mut Asides<'_>) {
        if let Some(reason) = &self.reason {
            out.say(Kind::Doubt, "gnomad.reason", &**reason);
        }
        let warnings: Vec<_> = self.warnings.iter().flatten().map(String::as_str).collect();
        if !warnings.is_empty() {
            let text = format!("{}.", quality_warning(&warnings));
            out.say(Kind::Doubt, "gnomad.warnings", text);
        }
        if let Some(on) = word(&self.more, "counted_on") {
            let text = format!("gnomAD counts this part on {on}.");
            out.say(Kind::Information, "gnomad.counted_on", text);
        }
    }
}

/// The number in a protein name such as `R506Q`.
fn number_in(name: &str) -> Option<u64> {
    let mut digits = name.split(|c: char| !c.is_ascii_digit());
    digits.find(|part| !part.is_empty())?.parse().ok()
}

impl AlsoListed {
    /// Another variant with this name. In a text ClinVar's records of it stand behind the sentence.
    fn say<'a>(&'a self, field: &str, out: &mut Asides<'a>) {
        let (name, variant) = (&self.name, &self.variant);
        let mut text = format!("ClinVar also lists {name} as another name for {variant}");
        if let Some(protein) = &self.protein {
            text += &format!(" ({protein})");
        }
        if out.way != Way::Text {
            text += ".";
            self.clinvar.iter().for_each(|found| found.say_records(out));
        }
        out.say_with(Kind::Doubt, field, text, self.clinvar.as_ref());
    }
}

impl OtherPlaces {
    /// Where else a name fits, for a row that names no transcript.
    fn in_full(&self, first: &OtherPlace) -> String {
        let on = first.name.split(':').next().unwrap_or_default();
        let class = first.classification.as_ref();
        let class = class.map_or_else(String::new, |class| format!(" as {class}"));
        let more = match self.count {
            0 | 1 => String::new(),
            2 => " There is 1 more such place.".to_owned(),
            count => format!(" There are {} more such places.", count - 1),
        };
        format!("On {on} the same name fits another place, which ClinVar lists{class}.{more}")
    }
}

impl ReadAs {
    /// What to know about this reading of a text. The service's own sentences come first.
    fn say<'a>(&'a self, input: &str, out: &mut Asides<'a>) {
        let protein_on = self.says_protein_on(input);
        out.service = self.sentences().unwrap_or_default();
        let numbers = numbers_beside(&self.more);
        for one in out.service.clone() {
            let mut others = numbers.iter().filter(|(_, others)| !others.is_empty());
            let kind = if others.any(|(number, _)| has_whole(one, number)) {
                Kind::Contradiction
            } else {
                Kind::Doubt
            };
            out.say(kind, "read_as.said", one);
        }
        if self.rsid_agrees == Some(false) && numbers.is_empty() {
            let text = "ClinVar gives another rs number.";
            out.say(Kind::Contradiction, "read_as.rsid_agrees", text);
        }
        if self.protein_agrees == Some(false) && protein_on.is_none() {
            let text = "The protein name in the text differs.";
            out.say(Kind::Contradiction, "read_as.protein_agrees", text);
        }
        say_rules("read_as.", &self.more, out);
        self.say_count(out);
        if let Some(places) = &self.other_places
            && let Some(first) = &places.first
        {
            let mut text = format!("The change also fits another place: {}.", first.name);
            if out.way == Way::Checked {
                text = places.in_full(first);
            }
            let names = [&*first.name];
            out.say_unless(&names, Kind::Doubt, "read_as.other_places", text);
        }
        for other in self.also_listed.iter().flatten() {
            other.say("read_as.also_listed", out);
        }
        self.say_reading(protein_on.as_deref(), out);
    }

    /// How the numbers in the text count, where that isn't as today.
    fn say_count(&self, out: &mut Asides<'_>) {
        let older = self.more.get("older_count").and_then(Value::as_object);
        if let Some(older) = older
            && let Some(today) = word(older, "protein")
        {
            let left_out = older.get("left_out").and_then(Value::as_u64);
            // Only the answer tells which name is the old one. A text can hold today's too.
            let old = self.old_name.as_deref().filter(|old| {
                let number = number_in(old).zip(left_out);
                number.is_some_and(|(old, more)| old.checked_add(more) == number_in(today))
            });
            let old = old.unwrap_or("A protein name in the text");
            let counts = match left_out {
                Some(1) => " without the first amino acid".to_owned(),
                Some(more) => format!(" without the first {more} amino acids"),
                None => " in an older way".to_owned(),
            };
            let text = format!("{old} counts{counts}. Today it's {today}.");
            out.say_unless(&[today], Kind::Correction, "read_as.older_count", text);
        }
        let above = self.more.get("number_above_todays").and_then(Value::as_i64);
        if let Some(above) = above.filter(|above| *above != 0) {
            let side = if above > 0 { "above" } else { "below" };
            let by = above.unsigned_abs();
            let text = format!("The DNA number in the text is {by} {side} today's.");
            out.say(Kind::Correction, "read_as.number_above_todays", text);
        }
    }

    /// What the text of a search has on the line about the reading.
    fn say_reading(&self, protein_on: Option<&str>, out: &mut Asides<'_>) {
        if let Some(name) = &self.old_name {
            let is = (Kind::Information, "read_as.old_name");
            let text = format!("ClinVar lists {name} as another name for it");
            let alone = format!("ClinVar lists {name} as another name for this variant.");
            out.say_on_line(&[name], is, &text, Some(alone));
        }
        if let Some(name) = &self.by_todays_numbers {
            let is = (Kind::Doubt, "read_as.by_todays_numbers");
            let text = format!("by today's numbers the text would mean {name}");
            out.say_on_line(&[name], is, &text, None);
        }
        if self.chose_default_transcript {
            let is = (Kind::Doubt, "read_as.chose_default_transcript");
            let text = "the gene's default transcript, and the paper may mean another";
            let name = &self.name;
            let alone = format!(
                "Read as {name} on the gene's default transcript. The paper may mean another."
            );
            // No sentence of the service covers it, whatever name it has.
            out.say_on_line(&[text], is, text, Some(alone));
        }
        if let (Some(said), Some(on)) = (protein_on, &self.protein_agrees_on) {
            let is = (Kind::Doubt, "read_as.protein_agrees_on");
            out.say_on_line(&[on], is, said, None);
        }
        if let Some(line) = &mut out.line {
            if self.protein_agrees == Some(true) && protein_on.is_none() {
                line.push("the protein name agrees".to_owned());
            }
            if self.rsid_agrees == Some(true) {
                line.push("the rs number agrees".to_owned());
            }
        }
        if let Some(build) = &self.also_fits {
            let is = (Kind::Doubt, "read_as.also_fits");
            let text = format!("this number also fits on {build}, so check the paper's build");
            out.say_on_line(&[&text], is, &text, None);
        }
        let parts = self.not_compared.as_deref().unwrap_or_default();
        if !parts.is_empty() {
            let is = (Kind::LeftOut, "read_as.not_compared");
            let names: Vec<_> = parts.iter().map(String::as_str).collect();
            let text = format!("not compared: {}", parts.join("; "));
            out.say_on_line(&names, is, &text, None);
        }
    }
}

impl TranscriptName {
    fn say_gene_today(&self, out: &mut Asides<'_>) {
        if let Some(today) = &self.gene_today {
            let text = renamed(&self.gene, today);
            out.say(Kind::Correction, "names.gene_today", text);
        }
    }

    /// What belongs to this transcript alone.
    fn say(&self, out: &mut Asides<'_>) {
        let protein = self.protein.as_ref();
        if let Some(error) = protein.and_then(|protein| protein.error.as_ref()) {
            out.say(Kind::Doubt, "names.protein.error", &*error.message);
        }
        self.say_gene_today(out);
        if let Some(bases) = self.from_splice_site {
            let text = splice_site(bases);
            out.say(Kind::Information, "names.from_splice_site", text);
        }
    }

    /// The same for the row of this transcript.
    fn say_in_row(&self, out: &mut Asides<'_>) {
        if let Some(note) = &self.note {
            out.say(Kind::Doubt, "names.note", &*note.message);
        }
        if let Some(error) = &self.error {
            out.say(Kind::Doubt, "names.error", &*error.message);
        }
        self.say(out);
    }

    /// Qualifications that belong to this transcript alone.
    pub fn warnings(&self) -> impl Iterator<Item = String> {
        self.gene_today
            .iter()
            .map(|today| renamed(&self.gene, today))
            .chain(self.from_splice_site.map(splice_site))
    }
}

impl ClinVarRecord {
    /// What to know about this record's classification, as the text shows it beside the record.
    pub fn notes(&self) -> impl Iterator<Item = &str> {
        let tumors = self.somatic_only.iter().map(|only| &*only.message);
        tumors.chain(word(&self.more, "filed_as").map(|filed| match filed {
            "haplotype" => "classified as a haplotype of this change alone",
            newer => newer,
        }))
    }
}

impl ClinVarRecord {
    /// The classes for a tumor, each with its kind and what a tier is about.
    fn classes_for_tumors(&self) -> Vec<String> {
        let all = tumor(self).filter_map(ClinVarClassification::with_kind);
        all.collect()
    }
}

impl ClinVar {
    fn say(&self, out: &mut Asides<'_>) {
        for text in self.listed_in_full() {
            out.say(Kind::Doubt, "clinvar.listed_by_name", text);
        }
        if let Some(place) = self.at_place() {
            out.say(Kind::Doubt, "clinvar.at_place", &*place.message);
        }
    }

    fn say_records(&self, out: &mut Asides<'_>) {
        for text in self.record_notes() {
            out.say(Kind::Doubt, "clinvar.records", text);
        }
    }

    /// What to know about each record, with its number, because one cell can hold several.
    pub(super) fn record_notes(&self) -> Vec<String> {
        let Self::Records { records, .. } = self else {
            return Vec::new();
        };
        let notes = records.iter().flat_map(|record| {
            let said = move |note| format!("ClinVar {}: {note}", record.variant_id);
            record.notes().map(said)
        });
        notes.collect()
    }

    /// Which other record of ClinVar has the change. The place of another change is said already.
    fn say_elsewhere(&self, release: Option<&str>, out: &mut Asides<'_>) {
        if self.at_place().is_none()
            && let Some(text) = self.elsewhere_in_full(release)
        {
            out.say(Kind::LeftOut, "clinvar.only_together", text);
        }
    }

    /// What the row of a checked table has no cell for: where else ClinVar has the change, that nobody
    /// can tell whether it has it, and the classes for tumors behind those for inherited disease.
    fn say_in_check(&self, release: Option<&str>, has_names: bool, out: &mut Asides<'_>) {
        match self {
            Self::Records { records, .. } => {
                for record in records {
                    let classes = record.classes_for_tumors();
                    if !classes.is_empty() && inherited(record).any(|one| one.text.is_some()) {
                        let id = record.variant_id;
                        let text = format!("ClinVar {id} for tumors: {}.", classes.join(", "));
                        out.say(Kind::Information, "clinvar.records.classifications", text);
                    }
                }
            }
            Self::Empty { .. } => {
                self.say_elsewhere(release, out);
                let is_open = self.elsewhere().is_none() && self.listed_by_name().is_empty();
                if !has_names && is_open {
                    out.say(Kind::LeftOut, "clinvar.status", NO_RECORD_FOUND);
                }
            }
        }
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

/// What to know about the names in a file or in the row of a checked table, which has no line for each.
fn say_names_together<'a>(
    names: impl Iterator<Item = &'a TranscriptName> + Clone,
    out: &mut Asides<'a>,
) {
    let doubt = |field| (Kind::Doubt, field);
    say_of_names(names.clone(), doubt("names.error"), out, |name| {
        let error = name.error.as_ref()?;
        Some((&error.code, error.message.as_str().into()))
    });
    say_of_names(names.clone(), doubt("names.protein.error"), out, |name| {
        let error = name.protein.as_ref()?.error.as_ref()?;
        Some((&error.code, error.message.as_str().into()))
    });
    for name in names.clone() {
        name.say_gene_today(out);
    }
    let near = (Kind::Information, "names.from_splice_site");
    say_of_names(names.clone(), near, out, |name| {
        Some(("", splice_site(name.from_splice_site?).into()))
    });
    say_name_notes(names, out);
}

/// What to know about the names.
fn say_names<'a>(names: Option<&'a [TranscriptName]>, out: &mut Asides<'a>) {
    let names = names.into_iter().flatten();
    if out.way == Way::File {
        return say_names_together(names, out);
    }
    // A table has columns for the rest, and the text a line.
    if out.way != Way::Table {
        names.clone().for_each(|name| name.say(out));
    }
    say_name_notes(names, out);
}

/// The notes on the names.
fn say_name_notes<'a>(
    names: impl Iterator<Item = &'a TranscriptName> + Clone,
    out: &mut Asides<'a>,
) {
    say_of_names(names, (Kind::Doubt, "names.note"), out, |name| {
        let note = name.note.as_ref()?;
        Some((&note.code, note.message.as_str().into()))
    });
}

/// Say what `find` has for each transcript, those that differ only in its name as one. A sentence that
/// isn't true of all that are shown names every one that it is about.
fn say_of_names<'a>(
    names: impl Iterator<Item = &'a TranscriptName> + Clone,
    (kind, field): (Kind, &str),
    out: &mut Asides<'a>,
    find: impl Fn(&'a TranscriptName) -> Option<(&'a str, Cow<'a, str>)>,
) {
    let mut said: Vec<(String, &str, Cow<'_, str>, Vec<&str>)> = Vec::new();
    for name in names.clone() {
        let Some((code, text)) = find(name) else {
            continue;
        };
        let same = text.replace(&name.transcript, "");
        match said.iter_mut().find(|(first, ..)| *first == same) {
            Some((.., on)) => on.push(&name.transcript),
            None => said.push((same, code, text, vec![&name.transcript])),
        }
    }
    // The row of a checked table can hold several changes, each at its own splice site.
    let is_named = out.way == Way::Checked && field == "names.from_splice_site";
    for (same, code, text, on) in said {
        let others = on.get(1..).unwrap_or_default();
        let text = if same.len() < text.len() {
            // It names the first itself.
            match others {
                [] => text.into_owned(),
                others => format!("{text} The same for {}.", listed(others)),
            }
        } else if is_named || on.len() < names.clone().count() {
            format!("{}: {text}", listed(&on))
        } else {
            text.into_owned()
        };
        out.say_coded(kind, field, code, &text);
    }
}

/// What to know about a variant, whichever transcript it is on.
fn say_variant(
    clinvar: Option<&ClinVar>,
    other_build: Option<&SameNumber>,
    without_canonical: Option<&[String]>,
    out: &mut Asides<'_>,
) {
    if let Some(clinvar) = clinvar {
        clinvar.say(out);
    }
    if let Some(there) = other_build {
        let text = &*there.message;
        out.say(Kind::Doubt, "same_number_on_other_build", text);
    }
    if let Some(clinvar) = clinvar {
        clinvar.say_records(out);
    }
    let genes = without_canonical.unwrap_or_default();
    let genes: Vec<_> = genes.iter().map(String::as_str).collect();
    if !genes.is_empty() {
        let genes = listed(&genes);
        let text = format!("The service has no canonical transcript of {genes}.");
        out.say(Kind::LeftOut, "genes_without_canonical", text);
    }
}

impl AnnotationResult {
    /// The sentences beside one allele of a file, shared by all its lines.
    pub(crate) fn allele_warnings(&self) -> String {
        let all = self.notes_on(Way::File);
        let all: Vec<_> = all.iter().map(|one| one.text.as_str()).collect();
        all.join(" ")
    }

    /// Everything about this answer that belongs to no single transcript.
    fn asides(&self, way: Way) -> Asides<'_> {
        let mut out = Asides::new(way);
        if let Some(read) = &self.read_as {
            read.say(&self.input, &mut out);
        }
        say_variant(
            self.clinvar.as_ref(),
            self.same_number_on_other_build.as_deref(),
            self.genes_without_canonical.as_deref(),
            &mut out,
        );
        if let Some(gnomad) = &self.gnomad {
            gnomad.say(&mut out);
        }
        out
    }

    /// The sentences beside this answer for one way out, each once.
    #[doc(hidden)]
    pub fn notes_on(&self, way: Way) -> Vec<Aside<'_>> {
        let mut out = self.asides(way);
        say_names(self.names.as_deref(), &mut out);
        out.list()
    }

    /// The same for the row of one transcript.
    #[doc(hidden)]
    pub fn notes_of_row(&self, name: Option<&TranscriptName>) -> Vec<String> {
        let mut out = self.asides(Way::Table);
        if let Some(name) = name {
            name.say_in_row(&mut out);
        }
        out.texts()
    }

    /// Make this the answer to a row of a file, which was sent in other words. A file's header names
    /// its build, and nobody wrote a name.
    pub fn answer_row(&mut self, row: &str) {
        row.clone_into(&mut self.input);
        self.read_as = None;
        self.same_number_on_other_build = None;
    }
}

impl NumberedVariant {
    /// The sentences about this change of a number.
    pub(super) fn note(&self, found: &SearchResult) -> String {
        let mut out = Asides::new(Way::Rows);
        if let Some(clinvar) = &self.clinvar {
            clinvar.say(&mut out);
            clinvar.say_records(&mut out);
        }
        found.say_combinations(&mut out);
        for note in self.notes() {
            out.say(Kind::Information, "variants.clinvar_name", note);
        }
        out.texts().join(" ")
    }
}

impl<'a> Candidates<'a> {
    /// What to know about this meaning of a name.
    fn asides(&self, way: Way) -> Asides<'a> {
        let mut out = Asides::new(way);
        let is_text = way == Way::Text;
        let (kind, field, means) = match self.means {
            "stop" => (
                Kind::Doubt,
                "unclear",
                Some("X may mean a stop.".to_owned()),
            ),
            "any_change" => {
                let text = "X may mean any change there.".to_owned();
                (Kind::Doubt, "unclear", Some(text))
            }
            _ => (Kind::Contradiction, "means", self.another_name()),
        };
        if let Some(mut text) = means {
            if is_text {
                text += &format!(" These are the changes for {}:", self.variant);
            }
            out.say(kind, field, text);
        }
        say_rules("", self.more, &mut out);
        if let Some(text) = note(self.more) {
            out.say(Kind::Doubt, "note", text);
        }
        if let Some(has) = self.canonical_has {
            let there = match &has.amino_acid {
                Some(amino_acid) => format!("which has {amino_acid} there"),
                None => "whose protein is shorter".to_owned(),
            };
            let transcript = &has.transcript;
            let start = if is_text { "" } else { "It is " };
            let end = if is_text { "" } else { "." };
            let text = format!("{start}not on the default transcript {transcript}, {there}{end}");
            out.say(Kind::Doubt, "canonical_has", text);
        }
        let names = self.older_names();
        if is_text && !names.is_empty() {
            let text = format!(
                "a paper with an older count may mean {}",
                names.join(" or ")
            );
            out.say(Kind::Doubt, "older_count", text);
        } else if self.older_count.iter().any(|older| older.clinvar.is_some())
            || way == Way::Checked && !names.is_empty()
        {
            out.say(Kind::Doubt, "older_count", older_meaning(&names));
        }
        for other in self.also_listed {
            other.say("also_listed", &mut out);
        }
        if let Some(text) = self.rename() {
            out.say(Kind::Correction, "gene_today", text);
        }
        if is_text && self.changes.is_empty() {
            let text = "no DNA change was found for this";
            out.say(Kind::LeftOut, "nothing", text);
        }
        out
    }

    /// The sentences that the text says before the DNA changes.
    #[doc(hidden)]
    pub fn notes(&self) -> Vec<Aside<'a>> {
        self.asides(Way::Text).list()
    }

    /// The sentences about the row of one DNA change.
    pub(super) fn note_of_row(&self, change: Option<&DnaChange>) -> String {
        let mut out = self.asides(Way::Rows);
        if let Some(change) = change {
            change.say(&mut out);
        }
        out.texts().join(" ")
    }

    /// The sentences about these meanings for the row of a checked table, and those about each of their
    /// changes, which name it.
    pub(super) fn notes_in_check(
        meanings: &[Self],
        release: Option<&str>,
    ) -> (Vec<Aside<'a>>, Vec<Aside<'a>>) {
        let mut own = Asides::new(Way::Checked);
        let mut each: Vec<(Aside<'a>, Vec<&str>)> = Vec::new();
        for meaning in meanings {
            own.said.extend(meaning.asides(Way::Checked).list());
            for change in meaning.changes {
                let mut about = Asides::new(Way::Checked);
                change.say(&mut about);
                if let Some(clinvar) = &change.clinvar {
                    clinvar.say_elsewhere(release, &mut about);
                }
                for aside in about.list() {
                    // The same about several changes is one sentence, which names them all.
                    match each.iter_mut().find(|(one, _)| *one == aside) {
                        Some((_, on)) => on.push(&change.hgvs_c),
                        None => each.push((aside, vec![&change.hgvs_c])),
                    }
                }
            }
        }
        // What an older count may mean is one sentence, even if the name has several meanings.
        let is_older = |aside: &Aside<'_>| aside.field == "older_count";
        if own.said.iter().filter(|aside| is_older(aside)).count() > 1 {
            own.said.retain(|aside| !is_older(aside));
            let names: Vec<_> = meanings.iter().flat_map(Self::older_names).collect();
            own.say(Kind::Doubt, "older_count", older_meaning(&names));
        }
        each.sort_by_key(|(aside, _)| aside.kind);
        let each = each.into_iter().map(|(aside, on)| Aside {
            text: format!("{}: {}", listed(&on), aside.text),
            ..aside
        });
        (own.list(), each.collect())
    }
}

fn older_meaning(names: &[String]) -> String {
    format!(
        "A paper with an older count may mean {}.",
        names.join(" or ")
    )
}

impl DnaChange {
    fn say(&self, out: &mut Asides<'_>) {
        if let Some(error) = &self.error {
            out.say(Kind::Doubt, "changes.error", cells::problem(error));
        }
        if let Some(clinvar) = &self.clinvar {
            clinvar.say(out);
            clinvar.say_records(out);
        }
        if let Some(text) = self.splice_site() {
            out.say(Kind::Information, "changes.from_splice_site", text);
        }
    }
}

impl SearchResult {
    /// ClinVar's records of several changes together that have the number too.
    fn say_combinations(&self, out: &mut Asides<'_>) {
        let number = self.number.as_deref().unwrap_or_default();
        let all = self.combinations.as_deref().unwrap_or_default();
        let text = match all {
            [] => return,
            [only] => {
                format!("ClinVar's record {only} of several changes together has {number} too.")
            }
            [first, ..] => format!(
                "{} ClinVar records of several changes together have {number} too, such as record {first}.",
                all.len()
            ),
        };
        out.say(Kind::LeftOut, "combinations", text);
    }

    fn say<'a>(&'a self, out: &mut Asides<'a>) {
        if let Some(read) = &self.read_as {
            read.say(&self.input, out);
        }
        say_variant(
            self.clinvar.as_deref(),
            self.same_number_on_other_build.as_deref(),
            self.genes_without_canonical.as_deref(),
            out,
        );
    }

    /// What the text says before the names: the sentences, and the parts of the line on how the name was
    /// read. There is no such line if the service says that itself, or if several changes can be meant.
    #[doc(hidden)]
    pub fn told(&self) -> (Vec<Aside<'_>>, Vec<String>) {
        let mut out = Asides::new(Way::Text);
        if let Some(read) = self.read_as.as_ref().filter(|read| read.said.is_none()) {
            let mut start = format!("read as {} on {}", read.name, read.assembly);
            if read.assembly_from == "text" {
                start += ", as written";
            }
            out.line = Some(vec![start]);
        }
        self.say(&mut out);
        if self.kind() == SearchKind::Variant && self.read_as.is_none() {
            let text = "this service doesn't say how it read this name";
            out.say(Kind::LeftOut, "read_as", text);
        }
        say_names(self.names.as_deref(), &mut out);
        self.say_combinations(&mut out);
        let line = out.line.take().unwrap_or_default();
        (out.list(), line)
    }

    /// The sentences for the row of a checked table that shows these names and this frequency.
    /// `has_names` is whether the service can tell that ClinVar has no record.
    pub(super) fn notes_in_check<'a>(
        &'a self,
        names: &[&'a TranscriptName],
        gnomad: Option<&Gnomad>,
        has_names: bool,
    ) -> Vec<Aside<'a>> {
        let mut out = Asides::new(Way::Checked);
        self.say(&mut out);
        if let Some(clinvar) = &self.clinvar {
            let release = self.releases.get("clinvar").map(String::as_str);
            clinvar.say_in_check(release, has_names, &mut out);
        }
        say_names_together(names.iter().copied(), &mut out);
        if let Some(gnomad) = gnomad {
            gnomad.say(&mut out);
        }
        out.list()
    }

    /// The sentences about the row of one transcript.
    pub(super) fn note_of_row(&self, name: Option<&TranscriptName>) -> String {
        let mut out = Asides::new(Way::Rows);
        self.say(&mut out);
        if let Some(name) = name {
            name.say_in_row(&mut out);
        }
        out.texts().join(" ")
    }
}

/// The sentences beside a command's one name, with the note and the distance that its answer can hold.
fn beside_name<'a>(input: &str, read: Option<&'a ReadAs>, more: &Map<String, Value>) -> Asides<'a> {
    let mut out = Asides::new(Way::Name);
    if let Some(read) = read {
        read.say(input, &mut out);
    }
    if let Some(text) = note(more) {
        out.say(Kind::Doubt, "note", text);
    }
    if let Some(bases) = more.get("from_splice_site").and_then(Value::as_u64) {
        out.say(Kind::Information, "from_splice_site", splice_site(bases));
    }
    out
}

impl GToCResult {
    /// The sentences beside this name.
    pub fn notes(&self) -> Vec<String> {
        let mut out = beside_name(&self.input, self.read_as.as_deref(), &self.more);
        self.name().say(&mut out);
        out.texts()
    }
}

macro_rules! notes_beside_name {
    ($($result:ty),+) => {
        $(impl $result {
            /// The sentences beside this answer.
            pub fn notes(&self) -> Vec<String> {
                beside_name(&self.input, self.read_as.as_deref(), &self.more).texts()
            }
        })+
    };
}

notes_beside_name!(
    CToGResult,
    NormalizeResult,
    ProteinProjectionResult,
    ValidationResult
);
