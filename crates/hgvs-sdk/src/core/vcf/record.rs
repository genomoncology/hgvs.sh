//! Everything that a service says about one variant, in the words of the website's opened row.

use super::super::asides::{NO_RECORD_FOUND, quality_warning};
use super::super::filter::Value;
use super::super::tumor::plain_use;
use super::super::{
    AnnotationResult, ClinVar, ClinVarClassification, ClinVarRecord, ClinVarSubmission, Gnomad,
    GnomadStatus, TranscriptName, Way, clinvar_month,
};
use super::frequency::{LARGE, LEFT_OUT, frequency};
use super::in_file::{capital, grouped};
use super::looked_up::{change, effect};
use super::present::{self, GROUPS, Variant, WAITING, format_share_percent, name as word};
use super::{Column, Shown};
use serde::Serialize;

/// What a service says about one variant, ready to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Record {
    /// Why there are no parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub without: Option<String>,
    /// Each with its title.
    pub parts: Vec<RecordPart>,
}

/// One part of it, such as what ClinVar has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecordPart {
    /// What it is about.
    pub title: String,
    /// Each with its label, which is empty if a sentence stands alone.
    pub facts: Vec<(String, String)>,
}

/// Where ClinVar shows a record, before its number.
const RECORDS: &str = "https://www.ncbi.nlm.nih.gov/clinvar/variation/";
const NO_TEXT: &str = "No description";

fn say(number: u64) -> String {
    grouped(&number.to_string())
}

fn group(id: &str) -> &str {
    word(GROUPS, id).unwrap_or(id)
}

fn part(title: impl Into<String>, facts: Vec<(String, String)>) -> RecordPart {
    let title = title.into();
    RecordPart { title, facts }
}

fn alone(says: impl Into<String>) -> (String, String) {
    (String::new(), says.into())
}

fn fact(label: &str, says: impl Into<String>) -> (String, String) {
    (label.to_owned(), says.into())
}

impl Record {
    /// It is on its way.
    #[doc(hidden)]
    pub fn waiting() -> Self {
        Self::without(WAITING.to_owned())
    }

    /// There is no answer.
    #[doc(hidden)]
    pub fn without(why: String) -> Self {
        Self {
            without: Some(why),
            parts: Vec::new(),
        }
    }

    /// `has_names` is whether the service can tell that ClinVar has no record.
    #[doc(hidden)]
    pub fn new(reply: &AnnotationResult, shown: &Shown, has_names: bool) -> Self {
        let all = reply.names.as_deref().unwrap_or_default();
        let matched: Vec<_> = shown.elsewhere.iter().collect();
        let name = shown.name.as_deref();
        let chromosome = name.and_then(|name| name.split('|').next());
        let mut parts = Vec::new();
        parts.extend(clinvar(reply, has_names));
        if let Some(gnomad) = &reply.gnomad {
            let release = reply.releases.get("gnomad").map_or("", String::as_str);
            parts.push(part(
                format!("How common is it? gnomAD {release}").trim_end(),
                how_common(reply, gnomad, chromosome.unwrap_or_default()),
            ));
        }
        let mut names = Vec::new();
        for one in matched {
            let on = one.transcript.as_deref().unwrap_or("another transcript");
            names.push(alone(format!(
                "Matches on {on} of {}. That isn’t a default transcript.",
                one.gene
            )));
        }
        let (usual, others): (Vec<_>, Vec<_>) = all.iter().partition(|name| name.canonical);
        names.extend(usual.iter().flat_map(|name| default_name(name)));
        names.push(fact(&reply.assembly, &*reply.hgvs_g));
        let notes = reply.notes_on(Way::Viewer).into_iter();
        names.extend(notes.map(|note| alone(note.text)));
        parts.push(part("Names", names));
        if let Some(partners) = shown.partners.as_ref().filter(|all| !all.is_empty()) {
            let partners = partners.iter().map(|one| {
                let mut signs = one.change.split('|');
                let mut next = || signs.next().unwrap_or_default();
                let (chrom, pos, from, to) = (next(), next(), next(), next());
                let row = say(one.row as u64);
                fact(
                    &one.gene.as_ref().map_or_else(
                        || "Its partner".to_owned(),
                        |gene| format!("Its partner in {gene}"),
                    ),
                    format!("{chrom}:{} {from}>{to}, row {row}", grouped(pos)),
                )
            });
            parts.push(part("Two hits in one gene", partners.collect()));
        }
        if !others.is_empty() {
            let count = others.len();
            let noun = if count == 1 {
                "transcript"
            } else {
                "transcripts"
            };
            let more = if usual.is_empty() { "" } else { "more " };
            let facts = others.iter().map(|name| other_name(name)).collect();
            parts.push(part(format!("{count} {more}{noun}"), facts));
        }
        Self {
            without: None,
            parts,
        }
    }
}

/* ---------- Names ---------- */

fn protein(name: &TranscriptName) -> String {
    let protein = name.protein.as_ref();
    if let Some(name) = protein.and_then(|protein| protein.hgvs_p.as_ref()) {
        return name.clone();
    }
    if let Some(error) = protein.and_then(|protein| protein.error.as_ref()) {
        return error.message.clone();
    }
    // A noncoding transcript has an `n.` name. For the rest, no name never means no change.
    match name.hgvs_c.as_deref().map(change) {
        Some(name) if name.starts_with("n.") => "None, this transcript is noncoding",
        _ => "Not known from the sequence alone",
    }
    .to_owned()
}

fn what_it_does(name: &TranscriptName) -> String {
    let effect = name.consequence.as_deref().map(effect);
    let mut said = effect.unwrap_or_else(|| "Can’t tell".to_owned());
    if let Some(bases) = name.from_splice_site {
        let noun = if bases == 1 { "base" } else { "bases" };
        said += &format!(", {} {noun} from a splice site", say(bases));
    }
    said
}

fn place(name: &TranscriptName) -> Option<String> {
    let place = name.location.as_ref()?;
    let region = serde_json::to_value(place.region?).ok()?;
    let (region, number, total) = (region.as_str()?.to_owned(), place.number?, place.total?);
    Some(format!("{region} {number} of {total}"))
}

fn label(name: &TranscriptName) -> Option<&'static str> {
    match name.label.as_deref()? {
        "mane_select" => Some("MANE Select"),
        "mane_plus_clinical" => Some("MANE Plus Clinical"),
        _ => None,
    }
}

fn default_name(name: &TranscriptName) -> Vec<(String, String)> {
    let mut said = Vec::new();
    let gene = match &name.gene_today {
        Some(today) => format!("{today}, called {} in our data", name.gene),
        None => name.gene.clone(),
    };
    said.push(fact("Gene", gene));
    let Some(change) = &name.hgvs_c else {
        let why = name.error.as_ref().map(|error| error.message.as_str());
        said.push(fact(&name.transcript, why.unwrap_or("Not named")));
        return said;
    };
    let label = label(name).map_or_else(String::new, |label| format!(" ({label})"));
    said.push(fact("Transcript", format!("{change}{label}")));
    said.push(fact("Protein", protein(name)));
    let place = place(name).map_or_else(String::new, |place| format!(", {place}"));
    said.push(fact(
        "What it does",
        format!("{}{place}", what_it_does(name)),
    ));
    said.extend(name.note.iter().map(|note| fact("Note", &*note.message)));
    said
}

fn other_name(name: &TranscriptName) -> (String, String) {
    let Some(coding) = &name.hgvs_c else {
        let why = name.error.as_ref().map(|error| error.message.as_str());
        return alone(format!(
            "{}: {}",
            name.transcript,
            why.unwrap_or("Not named")
        ));
    };
    let mut said = format!("{coding}, ");
    if !change(coding).starts_with("n.") {
        said += &format!("{}, ", change(&protein(name)));
    }
    said += &what_it_does(name);
    if let Some(label) = label(name) {
        said += &format!(", {label}");
    }
    if let Some(note) = &name.note {
        said += &format!(". {}", note.message);
    }
    alone(said)
}

/* ---------- How common it is ---------- */

fn highest(share: f64, id: &str, read: u64) -> String {
    format!("{share}, {}, {} alleles", group(id), say(read))
}

/// Where the variant is most common. The highest of the large groups is the one that `rare` goes by.
fn where_most(reply: &AnnotationResult, gnomad: &Gnomad) -> Vec<String> {
    let number = |column| match frequency(Some(reply), column) {
        Some(Value::Number(number)) => Some(number),
        _ => None,
    };
    let most = number(Column::GnomadMaxAf);
    let read = number(Column::GnomadMaxAn).map(|read| read as u64);
    let named = match frequency(Some(reply), Column::GnomadMaxGroup) {
        Some(Value::Text(name)) => Some(name),
        _ => None,
    };
    let mut said = vec![match (most, named, read) {
        (Some(most), Some(name), Some(read)) => {
            let of = if read < LARGE {
                "among few alleles"
            } else {
                "in a large group that gnomAD compares"
            };
            format!("Highest {of}: {}", highest(most, name, read))
        }
        (None, ..) => "gnomAD read hardly anyone in the groups that it compares.".to_owned(),
        _ => "Nobody has it in the large groups that gnomAD compares.".to_owned(),
    }];
    let groups = gnomad.groups.iter().flatten();
    let left_out = groups
        .filter(|one| LEFT_OUT.contains(&one.group.as_str()) && one.allele_number >= LARGE)
        .filter_map(|one| Some((one.frequency?, one)))
        .max_by(|one, other| one.0.total_cmp(&other.0));
    if let Some((share, one)) = left_out
        && share > most.unwrap_or_default()
    {
        let start = if named.is_some() { "Higher" } else { "Seen" };
        said.push(if one.group == "remaining" {
            let read = say(one.allele_number);
            format!("{start} among people in no group: {share}, {read} alleles")
        } else {
            let says = highest(share, &one.group, one.allele_number);
            format!("{start} in a group that it leaves out: {says}")
        });
    }
    if let Some(Some(own)) = &gnomad.highest
        && Some(own.group.as_str()) != named
        && let Some(share) = own.frequency
    {
        let says = highest(share, &own.group, own.allele_number);
        said.push(format!("gnomAD’s own highest: {says}"));
    }
    said
}

/// gnomAD's exact numbers.
fn how_common(
    reply: &AnnotationResult,
    gnomad: &Gnomad,
    chromosome: &str,
) -> Vec<(String, String)> {
    let mut said = match gnomad.status {
        GnomadStatus::NotCovered => {
            let why = gnomad.reason.as_deref().unwrap_or("It doesn’t say why");
            let why = why.trim_end_matches('.');
            vec![format!("gnomAD can’t say how common it is. {why}.")]
        }
        GnomadStatus::NotSeen => vec![present::NOT_SEEN_EXPLANATION.to_owned()],
        GnomadStatus::Zero => vec![present::ZERO_EXPLANATION.to_owned()],
        GnomadStatus::Seen => where_most(reply, gnomad),
    };
    if gnomad.status == GnomadStatus::Seen {
        let copies = Variant {
            chromosome: chromosome.to_owned(),
            two: gnomad.homozygotes,
            one: gnomad.hemizygotes,
            ..Variant::default()
        };
        let copies = copies.present().copies;
        let counted = copies.split(' ').map(|word| {
            let is_count = word.bytes().all(|sign| sign.is_ascii_digit());
            if is_count {
                grouped(word)
            } else {
                word.to_owned()
            }
        });
        said.extend((!copies.is_empty()).then(|| counted.collect::<Vec<_>>().join(" ")));
    }
    // The sentence about no copies says what `AC0` means.
    let is_said = |one: &&String| gnomad.status == GnomadStatus::Zero && *one == "AC0";
    let warnings = gnomad.warnings.iter().flatten().filter(|one| !is_said(one));
    let warnings: Vec<_> = warnings.map(String::as_str).collect();
    if !warnings.is_empty() {
        said.push(quality_warning(&warnings).replace('\'', "’"));
    }
    if gnomad.more.get("counted_on").and_then(|on| on.as_str()) == Some("X") {
        said.push("gnomAD counts this part on X.".to_owned());
    }
    let groups = gnomad.groups.iter().flatten().map(|one| {
        let share = one
            .frequency
            .map_or_else(|| "–".to_owned(), format_share_percent);
        let (seen, read) = (say(one.allele_count), say(one.allele_number));
        fact(
            group(&one.group),
            format!("{share}, {seen} of {read} alleles"),
        )
    });
    said.into_iter().map(alone).chain(groups).collect()
}

/* ---------- ClinVar ---------- */

fn clinvar(reply: &AnnotationResult, has_names: bool) -> Option<RecordPart> {
    let found = reply.clinvar.as_ref()?;
    let release = reply.releases.get("clinvar").map(String::as_str);
    let month = clinvar_month(release.unwrap_or_default());
    let mut said: Vec<_> = found.listed_in_full().into_iter().map(alone).collect();
    said.extend(found.elsewhere_in_full(None).map(alone));
    match found {
        ClinVar::Records { records, .. } => {
            // One that is classified as a haplotype of its own comes last.
            let is_haplotype = |one: &&ClinVarRecord| one.more.contains_key("filed_as");
            let (last, first): (Vec<_>, Vec<_>) = records.iter().partition(is_haplotype);
            for (at, record) in first.into_iter().chain(last).enumerate() {
                if at > 0 {
                    said.push(alone(""));
                }
                if is_haplotype(&record) {
                    said.push(alone(
                        "ClinVar classifies this change as a haplotype of its own.",
                    ));
                }
                said.extend(one_record(record));
            }
        }
        ClinVar::Empty { .. } if said.is_empty() => said.push(alone(if has_names {
            "ClinVar has no record of this change.".to_owned()
        } else {
            NO_RECORD_FOUND.replace('\'', "’")
        })),
        ClinVar::Empty { .. } => {}
    }
    Some(part(format!("ClinVar {month}").trim_end(), said))
}

fn one_record(record: &ClinVarRecord) -> Vec<(String, String)> {
    let mut said = Vec::new();
    let all = record.classifications.as_deref().unwrap_or_default();
    let of = |kind: &'static str| all.iter().filter(move |one| one.kind == kind);
    let review = |one: &ClinVarClassification| match &one.review_status {
        Some(review) => format!("{} ({})", one.summary(), review),
        None => one.summary(),
    };
    let mut inherited = of("germline").peekable();
    if inherited.peek().is_none() {
        said.push(fact("Inherited disease", "No classification"));
    }
    said.extend(inherited.map(|one| fact("Inherited disease", review(one))));
    if let (Some(only), Some((_, says))) = (&record.somatic_only, said.last_mut()) {
        *says += &format!(". {}", only.message);
    }
    let tumor = [
        ("somatic_clinical_impact", "Clinical impact"),
        ("oncogenicity", "Oncogenicity"),
    ];
    let of_tumor = tumor.into_iter().flat_map(|(kind, title)| {
        of(kind).map(move |one| fact("Tumor", format!("{title}: {}", review(one))))
    });
    let mut of_tumor: Vec<_> = of_tumor.collect();
    if let Some((_, says)) = of_tumor.last_mut() {
        let submissions = record.submissions.as_deref().unwrap_or_default();
        *says += &format!(". {}", about_drugs(submissions));
    } else {
        of_tumor.push(fact("Tumor", "No classification"));
    }
    said.extend(of_tumor);
    for one in of("no_classification") {
        said.push(alone(match one.text.as_deref() {
            Some("evidence_only") => {
                "ClinVar holds evidence for this change and no classification.".to_owned()
            }
            Some(text) => effect(text),
            None => "No classification".to_owned(),
        }));
    }
    let id = record.variant_id;
    said.push(fact("Record", format!("{RECORDS}{id}/")));
    said
}

/// In which condition the outlook is better or poorer, and in which one a tumor responds to a drug or
/// resists it, each with ClinVar's own word and its count.
fn about_drugs(submissions: &[ClinVarSubmission]) -> String {
    let about = |kind: &str| {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for submission in submissions {
            let all = submission.classifications.iter();
            for one in all.filter(|one| one.assertion_type.as_deref() == Some(kind)) {
                let says = one.clinical_significance.as_deref();
                let own = plain_use(Some(kind), says).unwrap_or_else(|| NO_TEXT.into());
                let word = says.map_or_else(String::new, |says| format!(" (ClinVar: {says})"));
                let place = match submission.conditions.as_deref() {
                    None => ", condition unclear here".to_owned(),
                    Some([]) => ", without a condition".to_owned(),
                    Some(all) => format!(" in {}", capital(&all.join("; "))),
                };
                let line = format!("{}{word}{place}", capital(&own));
                match counts.iter_mut().find(|(known, _)| *known == line) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((line, 1)),
                }
            }
        }
        let lines = counts.into_iter();
        lines
            .map(|(line, count)| format!("{line} ({count})."))
            .collect::<Vec<_>>()
    };
    let (mut said, drugs) = (about("prognostic"), about("therapeutic"));
    if !drugs.is_empty() {
        said.extend(drugs);
        said.push("ClinVar’s page names the drug.".to_owned());
        return said.join(" ");
    }
    said.push("No tumor tier is about therapy.".to_owned());
    let is_response = |one: &ClinVarClassification| {
        let text = one.text.as_deref().unwrap_or_default();
        text.eq_ignore_ascii_case("drug response")
    };
    let responses = submissions.iter();
    let responses = responses.filter(|one| one.classifications.iter().any(is_response));
    match responses.count() {
        0 => {}
        1 => said.push("1 submission is on drug response, without a tier.".to_owned()),
        count => said.push(format!(
            "{count} submissions are on drug response, without a tier."
        )),
    }
    said.join(" ")
}
