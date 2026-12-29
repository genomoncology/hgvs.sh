//! The values that an annotation reply holds for one allele, for the fields that need a lookup.
//!
//! "Looked up, nothing there" is an answer: the value is an empty list. A name that the service
//! refused, or didn't send, is [`Value::Unknown`].

use super::super::{
    AnnotationResult, ClinVar, ClinVarClassification, ClinVarRecord, NamePrediction,
    TranscriptName,
    filter::{Answer, Filter, Pairs, Value},
};
use super::frequency::frequency;
use super::present::{NO_CLASSIFICATION, NO_RECORD, NONE_FOUND};
use super::{COLUMNS, Column};

/// The main effects and the additional terms a filter can name.
pub(super) const CONSEQUENCES: &[&str] = &[
    "missense",
    "nonsense",
    "frameshift",
    "splice_donor",
    "splice_acceptor",
    "splice_region",
    "start_codon",
    "stop_loss",
    "inframe_deletion",
    "inframe_insertion",
    "complex_deletion",
    "complex_insertion",
    "compound_substitution",
    "exon_spanning",
    "synonymous",
    "stop_retained",
    "protein_altering_variant",
    "five_prime_utr",
    "three_prime_utr",
    "intronic",
    "promoter",
    "noncoding",
    "unknown",
];

/// The Sequence Ontology's code and name (sequenceontology.org) for each word that the service
/// gives a code. The other words have none.
const ONTOLOGY: &[(&str, &str, &str)] = &[
    ("SO:0001583", "missense_variant", "missense"),
    ("SO:0001587", "stop_gained", "nonsense"),
    ("SO:0001589", "frameshift_variant", "frameshift"),
    ("SO:0001575", "splice_donor_variant", "splice_donor"),
    ("SO:0001574", "splice_acceptor_variant", "splice_acceptor"),
    ("SO:0001630", "splice_region_variant", "splice_region"),
    ("SO:0001578", "stop_lost", "stop_loss"),
    ("SO:0001822", "inframe_deletion", "inframe_deletion"),
    ("SO:0001821", "inframe_insertion", "inframe_insertion"),
    ("SO:0001567", "stop_retained_variant", "stop_retained"),
    (
        "SO:0001818",
        "protein_altering_variant",
        "protein_altering_variant",
    ),
    ("SO:0001819", "synonymous_variant", "synonymous"),
    ("SO:0001623", "5_prime_UTR_variant", "five_prime_utr"),
    ("SO:0001624", "3_prime_UTR_variant", "three_prime_utr"),
    ("SO:0001627", "intron_variant", "intronic"),
    ("SO:0001619", "non_coding_transcript_variant", "noncoding"),
];

/// Names in the ontology that cover several of our words, by its own hierarchy. The words without
/// a code are here by their meaning. `start_lost` stands beside `start_codon`, although the service
/// gives that word no code, so it is only a suggestion.
const WIDER: &[(&str, &[&str])] = &[
    ("start_lost", &["start_codon"]),
    ("splice_site_variant", &["splice_donor", "splice_acceptor"]),
    (
        "splicing_variant",
        &["splice_donor", "splice_acceptor", "splice_region"],
    ),
    ("UTR_variant", &["five_prime_utr", "three_prime_utr"]),
    (
        "inframe_indel",
        &[
            "inframe_deletion",
            "inframe_insertion",
            "complex_deletion",
            "complex_insertion",
        ],
    ),
    (
        "nonsynonymous_variant",
        &[
            "missense",
            "nonsense",
            "start_codon",
            "stop_loss",
            "compound_substitution",
        ],
    ),
];

const AMINO_ACIDS: &[(&str, char)] = &[
    ("Ala", 'A'),
    ("Arg", 'R'),
    ("Asn", 'N'),
    ("Asp", 'D'),
    ("Cys", 'C'),
    ("Gln", 'Q'),
    ("Glu", 'E'),
    ("Gly", 'G'),
    ("His", 'H'),
    ("Ile", 'I'),
    ("Leu", 'L'),
    ("Lys", 'K'),
    ("Met", 'M'),
    ("Phe", 'F'),
    ("Pro", 'P'),
    ("Sec", 'U'),
    ("Ser", 'S'),
    ("Ter", '*'),
    ("Thr", 'T'),
    ("Trp", 'W'),
    ("Tyr", 'Y'),
    ("Val", 'V'),
];

/// ClinVar's stars (ncbi.nlm.nih.gov/clinvar/docs/review_status). A status that isn't here has
/// an unknown number of them.
const STARS: &[(&str, u8)] = &[
    ("practice guideline", 4),
    ("reviewed by expert panel", 3),
    ("criteria provided, multiple submitters, no conflicts", 2),
    ("criteria provided, multiple submitters", 2),
    ("criteria provided, conflicting classifications", 1),
    ("criteria provided, conflicting interpretations", 1),
    ("criteria provided, single submitter", 1),
    ("no assertion criteria provided", 0),
    ("no assertion provided", 0),
    ("no classification provided", 0),
    ("no classification for the single variant", 0),
    ("no classifications from unflagged records", 0),
];

/// ClinVar's terms for inherited disease, from ncbi.nlm.nih.gov/clinvar/docs/clinsig. The page
/// also says how a record combines them. Three aren't there: `confers sensitivity` is in the
/// schema for submitters (github.com/ncbi/clinvar), and `association not found` and
/// `no classifications from unflagged records` are in ClinVar's releases.
pub(super) const INHERITED_TERMS: &[&str] = &[
    "Pathogenic",
    "Likely pathogenic",
    "Pathogenic, low penetrance",
    "Likely pathogenic, low penetrance",
    "Established risk allele",
    "Likely risk allele",
    "Uncertain risk allele",
    "Uncertain significance",
    "VUS-high",
    "VUS-mid",
    "VUS-low",
    "Likely benign",
    "Benign",
    "Conflicting classifications of pathogenicity",
    "Affects",
    "association",
    "association not found",
    "confers sensitivity",
    "drug response",
    "protective",
    "risk factor",
    "other",
    "not provided",
    "conflicting data from submitters",
    "no classifications from unflagged records",
];

/// ClinVar's terms for tumors, first for oncogenicity and then for clinical impact, from
/// github.com/ncbi/clinvar, `somatic_classifications/ClassificationOnClinVar.md`.
pub(super) const TUMOR_TERMS: &[&str] = &[
    "Oncogenic",
    "Likely oncogenic",
    "Uncertain significance",
    "Likely benign",
    "Benign",
    "Conflicting classifications of oncogenicity",
    "Tier I - Strong",
    "Tier II - Potential",
    "Tier III - Unknown",
    "Tier IV - Benign/Likely benign",
];

const CONFLICTING: &str = "Conflicting classifications of pathogenicity";

/// How a list of classifications for inherited disease runs, from pathogenic to benign.
pub(super) const INHERITED_ORDER: &[&str] = &[
    "Pathogenic",
    "Pathogenic/Likely pathogenic",
    "Likely pathogenic",
    CONFLICTING,
    "Uncertain significance",
    "Likely benign",
    "Benign/Likely benign",
    "Benign",
];

/// The same for a tumor.
pub(super) const TUMOR_ORDER: &[&str] = &[
    "Oncogenic",
    "Likely oncogenic",
    "Tier I - Strong",
    "Tier II - Potential",
    "Tier III - Unknown",
    "Tier IV - Benign/Likely benign",
    "Uncertain significance",
    "Likely benign",
    "Benign",
];

/// The classifications that somebody who asks for this one is likely to want to know of. ClinVar
/// calls a variant conflicting when some laboratories call it pathogenic and others don't. A tumor
/// classification has none.
pub(super) fn near(column: Column, term: &str) -> &'static [&'static str] {
    const NEAR: &[(&str, &[&str])] = &[
        ("Pathogenic", &["Likely pathogenic", CONFLICTING]),
        ("Likely pathogenic", &["Pathogenic", CONFLICTING]),
        ("Uncertain significance", &[CONFLICTING]),
        ("Likely benign", &["Benign", CONFLICTING]),
        ("Benign", &["Likely benign", CONFLICTING]),
    ];
    let mut entries = NEAR.iter().filter(|_| column == Column::ClinVar);
    let entry = entries.find(|(asked, _)| asked.eq_ignore_ascii_case(term));
    entry.map_or(&[], |(_, near)| near)
}

const INHERITED: &[&str] = &["germline"];
const TUMOR: &[&str] = &["somatic_clinical_impact", "oncogenicity"];
/// The one that is a tier.
pub(super) const TIER: &[&str] = &["somatic_clinical_impact"];

/// Our word for a name or a code in the ontology, or the text itself.
pub(super) fn consequence_word(text: &str) -> &str {
    let entry = ONTOLOGY
        .iter()
        .find(|(code, name, _)| code.eq_ignore_ascii_case(text) || name.eq_ignore_ascii_case(text));
    entry.map_or(text, |(.., word)| word)
}

/// Our words that a wider name in the ontology covers.
pub(super) fn covered_consequences(text: &str) -> &'static [&'static str] {
    let entry = WIDER
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text));
    entry.map_or(&[], |(_, words)| words)
}

/// `Val600Glu` from `NP_004324.2:p.(Val600Glu)`.
pub(super) fn bare_protein(text: &str) -> &str {
    let change = text.rsplit(':').next().unwrap_or(text);
    let change = change.strip_prefix("p.").unwrap_or(change);
    let inside = change.strip_prefix('(').and_then(|c| c.strip_suffix(')'));
    inside.unwrap_or(change)
}

/// `V600E` from `Val600Glu`.
fn short_protein(long: &str) -> String {
    let mut short = String::with_capacity(long.len());
    let mut rest = long;
    while let Some(first) = rest.chars().next() {
        let found = AMINO_ACIDS
            .iter()
            .find_map(|(code, letter)| Some((rest.strip_prefix(code)?, *letter)));
        let (after, letter) = found.unwrap_or((rest.split_at(first.len_utf8()).1, first));
        short.push(letter);
        rest = after;
    }
    short
}

/// A ClinVar classification that is all that keeps an allele out.
#[derive(Clone, Copy, Debug)]
pub struct NearMiss<'r> {
    /// The field that it belongs to.
    pub column: Column,
    /// The classification.
    pub text: &'r str,
    /// Whether the filter would take the allele in with `has` in place of `=` or `in`, because it
    /// asks for one of the classification's terms.
    pub by_term: bool,
    /// The term by which `has` takes it in: one that the filter asks for, or else the first that is
    /// close to one of those. None if no known term does.
    pub term: Option<&'static str>,
}

impl<'r> NearMiss<'r> {
    fn new(filter: &Filter<Column>, wider: &Filter<Column>, column: Column, text: &'r str) -> Self {
        let field = COLUMNS.iter().find(|field| field.id == column);
        let held = field.map_or_else(Vec::new, |field| field.kind.terms_in(text));
        let first = |terms: Vec<&'static str>| terms.into_iter().find(|term| held.contains(term));
        let own = first(filter.asked_terms(column));
        let mut close = wider.asked_terms(column);
        close.sort_by_cached_key(|term| column.place_in_list(term));
        Self {
            column,
            text,
            by_term: own.is_some(),
            term: own.or_else(|| first(close)),
        }
    }
}

/// Where ClinVar has a variant that has no record of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherRecord {
    /// In a combination with others.
    Together,
    /// As a haplotype.
    Haplotype,
}

/// Where the filter reads its values from, for one allele that was looked up.
pub(super) struct Reply<'r> {
    names: Vec<Name<'r>>,
    records: Vec<&'r ClinVarRecord>,
    has_clinvar: bool,
    has_names: bool,
    result: &'r AnnotationResult,
}

/// A transcript, or a gene that the variant is in although none of the transcripts that a person
/// listed is.
struct Name<'r> {
    gene: &'r str,
    genes: Value<'r>,
    row: Option<&'r TranscriptName>,
    effects: Value<'r>,
    #[expect(
        clippy::disallowed_types,
        reason = "Compute the short name once per transcript and only for filters that read it"
    )]
    short_protein: std::cell::OnceCell<String>,
}

impl<'r> Reply<'r> {
    /// `has_names` says that the service has ClinVar's list of names, so that "no record" means that
    /// there is none.
    pub(super) fn new(result: &'r AnnotationResult, has_names: bool) -> Self {
        let mut names: Vec<_> = overlapping(result).map(Name::of).collect();
        for gene in result.genes_without_canonical.iter().flatten() {
            if !names.iter().any(|name| name.gene == gene) {
                names.push(Name {
                    gene,
                    genes: Value::Text(gene),
                    row: None,
                    effects: Value::Unknown,
                    short_protein: Default::default(),
                });
            }
        }
        Self::with(names, result, has_names)
    }

    /// The gene and the transcript of each name, with a reply that holds only that one.
    pub(super) fn each_name(self) -> impl Iterator<Item = ((&'r str, Option<&'r str>), Self)> {
        let Self {
            names,
            records,
            has_clinvar,
            has_names,
            result,
        } = self;
        names.into_iter().map(move |name| {
            let what = (name.gene, name.row.map(|row| row.transcript.as_str()));
            let alone = Self {
                names: vec![name],
                records: records.clone(),
                has_clinvar,
                has_names,
                result,
            };
            (what, alone)
        })
    }

    /// Only this one of the allele's transcripts, or none.
    pub(super) fn of_transcript(
        result: &'r AnnotationResult,
        row: Option<&'r TranscriptName>,
        has_names: bool,
    ) -> Self {
        Self::with(row.map(Name::of).into_iter().collect(), result, has_names)
    }

    fn with(names: Vec<Name<'r>>, result: &'r AnnotationResult, has_names: bool) -> Self {
        Self {
            names,
            records: match &result.clinvar {
                Some(ClinVar::Records { records, .. }) => records.iter().collect(),
                _ => Vec::new(),
            },
            has_clinvar: result.clinvar.is_some(),
            has_names,
            result,
        }
    }

    /// Possible `(left, right)` answers for this reply when columns matching `right_unknown` are
    /// unknown on the right, and how many of the filter's [steps](Filter::steps), from the first,
    /// hold on the left for the best transcript and ClinVar record.
    pub(super) fn pairs_by_step<'v>(
        &self,
        filter: &Filter<Column>,
        in_file: &impl Fn(Column) -> Value<'v>,
        right_unknown: &impl Fn(Column) -> bool,
    ) -> (Pairs, usize) {
        let (mut answer, mut most) = (Pairs::same(Answer::No), 0);
        for values in self.cases() {
            let (each, steps) = filter.pairs_by_step(
                &|column| Some(values(column).unwrap_or_else(|| in_file(column))),
                right_unknown,
            );
            most = most.max(steps);
            answer = answer.or(each);
            if answer == Pairs::same(Answer::Yes) {
                break;
            }
        }
        (answer, most)
    }

    /// Conditions joined by and must hold on the same transcript and record.
    pub(super) fn cases<'a>(
        &'a self,
    ) -> impl Iterator<Item = impl Fn(Column) -> Option<Value<'a>>> {
        or_none(self.names.iter())
            .into_iter()
            .flat_map(move |name| {
                or_none(self.records.iter().copied())
                    .into_iter()
                    .map(move |record| move |column| self.value(column, name, record))
            })
    }

    /// What the column holds, for each transcript or each ClinVar record. gnomAD has one value.
    pub(super) fn values(&self, column: Column) -> Vec<Value<'_>> {
        if let Some(value) = frequency(Some(self.result), column) {
            return vec![value];
        }
        let is_clinvar = column
            .reply_field()
            .is_some_and(|field| field.starts_with("clinvar"));
        let of_records = or_none(self.records.iter().copied()).into_iter();
        let of_names = or_none(self.names.iter()).into_iter();
        if is_clinvar {
            let values = of_records.filter_map(|record| self.value(column, None, record));
            values.collect()
        } else {
            let values = of_names.filter_map(|name| self.value(column, name, None));
            values.collect()
        }
    }

    /// Where ClinVar has the variant, if it has no record of its own and the filter could keep it
    /// with one.
    pub(super) fn other_record<'v>(
        &'v self,
        filter: &Filter<Column>,
        in_file: &impl Fn(Column) -> Value<'v>,
    ) -> Option<OtherRecord> {
        let found = match &self.result.clinvar {
            Some(ClinVar::Empty {
                only_together: Some(_),
                ..
            }) => OtherRecord::Together,
            Some(ClinVar::Empty {
                as_haplotype: Some(_),
                ..
            }) => OtherRecord::Haplotype,
            _ => return None,
        };
        let is_open = |name| {
            let value = |column: Column| {
                let field = column.reply_field();
                if field.is_some_and(|field| field.starts_with("clinvar")) {
                    return None;
                }
                let looked_up = self.value(column, name, None);
                Some(looked_up.unwrap_or_else(|| in_file(column)))
            };
            filter.outlook_by_step(&value).0.can_be(Answer::Yes)
        };
        or_none(self.names.iter())
            .into_iter()
            .any(is_open)
            .then_some(found)
    }

    /// The classification that keeps the allele out: `wider` accepts it and `filter` doesn't, and
    /// everything else that the filter asks for holds.
    pub(super) fn near_miss<'v>(
        &'v self,
        filter: &Filter<Column>,
        wider: &Filter<Column>,
        in_file: &impl Fn(Column) -> Value<'v>,
    ) -> Option<NearMiss<'r>> {
        for name in or_none(self.names.iter()) {
            for record in self.records.iter().copied() {
                let answer = wider.answer(&|column| {
                    let looked_up = self.value(column, name, Some(record));
                    looked_up.unwrap_or_else(|| in_file(column))
                });
                if answer != Answer::Yes {
                    continue;
                }
                for (column, kinds) in [(Column::ClinVar, INHERITED), (Column::ClinVarTumor, TUMOR)]
                {
                    let is_near =
                        |text: &&str| wider.accepts(column, text) && !filter.accepts(column, text);
                    let mut entries = classifications(record, kinds);
                    let found = entries.find_map(|entry| entry.text.as_deref().filter(is_near));
                    if let Some(text) = found {
                        return Some(NearMiss::new(filter, wider, column, text));
                    }
                }
            }
        }
        None
    }

    fn value<'v>(
        &'v self,
        column: Column,
        name: Option<&'v Name<'v>>,
        record: Option<&'v ClinVarRecord>,
    ) -> Option<Value<'v>> {
        let none = Value::Texts(Vec::new());
        Some(match column {
            Column::Gene => name.map_or(none, |name| name.genes.clone()),
            Column::Transcript => name.map_or(none, Name::transcript),
            Column::Consequence => name.map_or(none, |name| name.effects.clone()),
            Column::Protein => name.map_or(none, Name::protein),
            Column::ClinVar
            | Column::ClinVarTumor
            | Column::ClinVarTumorUse
            | Column::ClinVarStars
            | Column::ClinVarTumorStars
            | Column::ClinVarId
                if !self.has_clinvar =>
            {
                Value::Unknown
            }
            Column::ClinVar | Column::ClinVarTumor => {
                let value = record.map_or(none, |record| texts(record, kinds_of(column)));
                self.explained(column, value)
            }
            Column::ClinVarTumorUse => record.map_or(none, uses),
            Column::ClinVarStars | Column::ClinVarTumorStars => {
                record.map_or(none, |record| most_stars(record, kinds_of(column)))
            }
            Column::ClinVarId => {
                record.map_or(none, |record| Value::Number(record.variant_id.get() as f64))
            }
            _ => return frequency(Some(self.result), column),
        })
    }
}

impl Reply<'_> {
    /// Say why there is no value, if the column has none for the variant at all.
    fn explained<'v>(&self, column: Column, value: Value<'v>) -> Value<'v> {
        let is_answer = match &value {
            Value::Texts(texts) if texts.is_empty() => true,
            Value::Missing => false,
            _ => return value,
        };
        let Some(word) = self.without(column) else {
            return value;
        };
        Value::Without {
            word,
            is_answer,
            // It has no record, so all that a change without one can be is open.
            surely_not: (word == NONE_FOUND).then_some(&[NO_CLASSIFICATION]),
        }
    }

    /// The word of a cell that has no classification. None if it has one, or if the service left
    /// ClinVar out.
    fn without(&self, column: Column) -> Option<&'static str> {
        let clinvar = self.result.clinvar.as_ref()?;
        if matches!(clinvar, ClinVar::Empty { .. }) {
            let none = if self.has_names {
                NO_RECORD
            } else {
                NONE_FOUND
            };
            return Some(clinvar.elsewhere_word().unwrap_or(none));
        }
        let mut records = self.records.iter();
        let has_text = records.any(|record| {
            classifications(record, kinds_of(column)).any(|entry| entry.text.is_some())
        });
        (!has_text).then_some(NO_CLASSIFICATION)
    }
}

/// Keep the common single value allocation-free. Resolve aliases once per transcript.
fn words<'r>(mut names: impl Iterator<Item = &'r str>) -> Value<'r> {
    let Some(first) = names.next() else {
        return Value::Missing;
    };
    let mut others = names.filter(|name| *name != first);
    let Some(second) = others.next() else {
        return Value::Text(first);
    };
    let mut all = vec![first, second];
    all.extend(others);
    Value::Texts(all)
}

impl<'r> Name<'r> {
    fn of(row: &'r TranscriptName) -> Self {
        let effects = if row.error.is_some() {
            Value::Unknown
        } else {
            let terms = row
                .so_terms
                .iter()
                .flatten()
                .map(|term| consequence_word(term));
            words(row.consequence.as_deref().into_iter().chain(terms))
        };
        Self {
            gene: &row.gene,
            genes: words(row.gene_names()),
            effects,
            row: Some(row),
            short_protein: Default::default(),
        }
    }

    /// The transcript's row, if the service could name the change on it.
    fn named(&self) -> Option<&'r TranscriptName> {
        self.row.filter(|row| row.error.is_none())
    }

    fn transcript(&self) -> Value<'_> {
        self.row.map_or(Value::Unknown, |row| {
            let accession = row.transcript.split('.').next().unwrap_or_default();
            Value::Texts(vec![row.transcript.as_str(), accession])
        })
    }

    fn protein(&self) -> Value<'_> {
        let Some(row) = self.named() else {
            return Value::Unknown;
        };
        match &row.protein {
            Some(protein) if protein.prediction == NamePrediction::Refused => Value::Unknown,
            Some(protein) => Value::Texts(protein.hgvs_p.as_deref().map_or(Vec::new(), |name| {
                let long = bare_protein(name);
                vec![long, self.short_protein.get_or_init(|| short_protein(long))]
            })),
            None => Value::Texts(Vec::new()),
        }
    }
}

/// Transcripts reached by the change, in the order of the displayed reply.
pub(super) fn overlapping(result: &AnnotationResult) -> impl Iterator<Item = &TranscriptName> {
    result.names.iter().flatten().filter(|row| !no_overlap(row))
}

/// Whether the row is for a transcript that a person listed and that the variant doesn't reach.
pub(super) fn no_overlap(row: &TranscriptName) -> bool {
    let error = row.error.as_ref();
    error.is_some_and(|error| error.code == "no_overlap")
}

/// The classifications that a field reads.
pub(super) fn kinds_of(column: Column) -> &'static [&'static str] {
    match column {
        Column::ClinVarTumor | Column::ClinVarTumorStars => TUMOR,
        _ => INHERITED,
    }
}

/// The texts of the classifications of these kinds.
fn texts<'v>(record: &'v ClinVarRecord, kinds: &[&str]) -> Value<'v> {
    let mut texts = Vec::new();
    for entry in classifications(record, kinds) {
        let Some(text) = entry.text.as_deref() else {
            return Value::Missing;
        };
        texts.push(text);
    }
    Value::Texts(texts)
}

/// What the record's tumor tier is about.
fn uses(record: &ClinVarRecord) -> Value<'_> {
    let mut uses = Vec::new();
    for entry in classifications(record, TIER) {
        let Some(words) = entry.own_words() else {
            return Value::Unknown;
        };
        uses.extend(words);
    }
    Value::Texts(uses)
}

/// Each item, or a single none when there are no items.
fn or_none<T>(items: impl Iterator<Item = T>) -> Vec<Option<T>> {
    let mut found: Vec<_> = items.map(Some).collect();
    if found.is_empty() {
        found.push(None);
    }
    found
}

/// The classifications of these kinds.
pub(super) fn classifications<'v>(
    record: &'v ClinVarRecord,
    kinds: &[&str],
) -> impl Iterator<Item = &'v ClinVarClassification> {
    let entries = record.classifications.iter().flatten();
    entries.filter(|entry| kinds.contains(&entry.kind.as_str()))
}

/// The classifications for a tumor.
pub(in super::super) fn tumor(
    record: &ClinVarRecord,
) -> impl Iterator<Item = &ClinVarClassification> {
    classifications(record, TUMOR)
}

/// The classifications for inherited disease.
pub(in super::super) fn inherited(
    record: &ClinVarRecord,
) -> impl Iterator<Item = &ClinVarClassification> {
    classifications(record, INHERITED)
}

/// The most stars among them, if ClinVar gives a status that we know.
pub(in super::super) fn inherited_stars(record: &ClinVarRecord) -> Option<u8> {
    inherited(record).filter_map(stars).max()
}

/// The stars of one classification, if its status is a known one.
pub(super) fn stars(entry: &ClinVarClassification) -> Option<u8> {
    let status = entry.review_status.as_deref()?;
    let known = STARS.iter().find(|(name, _)| *name == status)?;
    Some(known.1)
}

/// The highest number among the record's classifications of these kinds.
pub(super) fn most_stars<'v>(record: &'v ClinVarRecord, kinds: &[&str]) -> Value<'v> {
    let mut most = None;
    for entry in classifications(record, kinds) {
        let Some(stars) = stars(entry) else {
            return Value::Missing;
        };
        most = most.max(Some(stars));
    }
    most.map_or(Value::Texts(Vec::new()), |stars| {
        Value::Number(f64::from(stars))
    })
}
