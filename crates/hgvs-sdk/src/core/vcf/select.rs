//! Decides which alleles of a row a filter keeps: first from the file, then from a lookup.

use super::super::{
    AnnotationResult, TranscriptName,
    filter::{ANY, Answer, Filter, MISSING, Outlook, Pairs, Value},
};
use super::columns::{Allele, NO_COPY};
use super::frequency::cannot_say;
use super::reply::{NearMiss, OtherRecord, Reply, near, no_overlap};
use super::share::{Doubts, Share, Source};
use super::{COLUMNS, Column, Row};

/// A filter and the samples it reads in one file.
///
/// [`screen`](Self::screen) says what the file alone settles, so that the caller looks up no more
/// alleles than it must. [`decide`](Self::decide) gives the answer once an allele is looked up.
#[derive(Clone, Debug)]
pub struct RowFilter {
    filter: Filter<Column>,
    pub(crate) pairs: Option<super::Trio>,
    pub(super) pair_step: usize,
    /// It also takes the classifications close to those that the filter asks for. None if it asks
    /// for none.
    wider: Option<Filter<Column>>,
    /// None if no condition asks how common a variant is.
    unsaid: Option<Unsaid>,
    pub(super) shares: Vec<Share>,
    /// A column that the caller reads beside the conditions.
    beside: Option<Column>,
    samples: Vec<usize>,
    looks_up: bool,
    only_carried: bool,
    left_out_by_share: bool,
    has_names: bool,
}

/// How to find the alleles that the filter leaves out because gnomAD can't say how common they are.
#[derive(Clone, Debug)]
struct Unsaid {
    /// The steps that ask nothing of gnomAD.
    others: Filter<Column>,
    /// Those and one more condition, which finds the alleles.
    finds: String,
    /// It finds others too, because a step asks for more than a frequency.
    finds_others: bool,
    /// A condition reads the highest frequency among the groups.
    compares: bool,
}

impl Unsaid {
    fn new(filter: &Filter<Column>) -> Option<Self> {
        if !filter.names(&Column::is_frequency) {
            return None;
        }
        let compares = filter.names(&Column::compares_groups);
        let others = filter.without(&Column::is_frequency);
        let steps = others.steps().iter().map(|step| step.text.as_str());
        let last = if compares {
            "gnomad_max_af = missing"
        } else {
            "gnomad = not_covered"
        };
        let steps: Vec<_> = steps.chain([last]).collect();
        Some(Self {
            finds: steps.join(" and ").replace(char::is_control, " "),
            finds_others: filter.mixes(&Column::is_frequency),
            others,
            compares,
        })
    }
}

/// One alternate allele with its own values, wherever they are kept.
///
/// A [`Row`] gives them from the file. A caller that keeps them in another form implements this,
/// so that a filter treats both the same.
pub trait AlleleValues<'a> {
    /// The value of a column that needs no lookup. See [`Column::reply_field`].
    fn value(&self, column: Column) -> Value<'a>;
    /// False for the `.` of a row without an alternate allele.
    fn is_alternate(&self) -> bool;
    /// Whether the sample carries this allele. Yes if the row says nothing about it, and unknown
    /// if any copy is uncalled.
    fn is_carried(&self) -> Answer;
}

impl<'a> AlleleValues<'a> for Allele<'a, '_> {
    fn value(&self, column: Column) -> Value<'a> {
        self.value(column)
    }

    fn is_alternate(&self) -> bool {
        self.alt != "."
    }

    fn is_carried(&self) -> Answer {
        self.is_carried()
    }
}

/// What the file alone says about one alternate allele.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screened {
    pub(crate) origin: Option<super::family::hits::Origin>,
    /// The answers that a lookup could still give.
    pub outlook: Outlook,
    /// The allele is left out only because the sample has no copy of it.
    pub not_carried: bool,
    /// The shares that decided, once there is an answer.
    pub(super) doubts: Doubts,
    /// How many of the filter's [steps](Filter::steps), from the first, may still all hold.
    pub steps: usize,
}

impl RowFilter {
    /// `samples` holds the places of the samples to read. With none, every sample field is
    /// missing. With several, only the first counts for now.
    pub fn new(mut filter: Filter<Column>, samples: Vec<usize>) -> Self {
        let pairs = filter.read_fields().into_iter().find_map(|c| match c {
            Column::Trio(super::FamilyWord::TwoHits, trio) => Some(trio),
            _ => None,
        });
        let pair_step = pairs.map_or(0, |_| filter.steps_before(&Column::two_hits));
        if pairs.is_some() {
            filter.defer(&Column::two_hits);
        }
        let looks_up = filter.names(&|column| column.reply_field().is_some());
        Self {
            pairs,
            pair_step,
            only_carried: only_carried(&filter, looks_up, &samples),
            looks_up,
            wider: (pairs.is_none() && filter.names(&is_classification))
                .then(|| filter.widened(&near)),
            unsaid: if pairs.is_some() {
                None
            } else {
                Unsaid::new(&filter)
            },
            beside: None,
            shares: Share::all(&filter),
            filter,
            samples,
            left_out_by_share: false,
            has_names: false,
        }
    }

    /// Whether the service has ClinVar's list of names, as `clinvar_combinations` in its `/info`
    /// says. Without it nobody can tell "no record" from a record under another name.
    #[must_use]
    pub fn with_names(mut self, has_names: bool) -> Self {
        self.has_names = has_names;
        self
    }

    /// Whether the service has that list, as far as anybody said.
    pub fn has_names(&self) -> bool {
        self.has_names
    }

    /// Keep instead the passed alleles that this filter leaves out only because nobody counted
    /// their share.
    #[must_use]
    pub fn left_out_by_share(mut self) -> Self {
        self.left_out_by_share = true;
        self.wider = None;
        self.unsaid = None;
        self
    }

    /// Whether this looks for the passed alleles left out because nobody counted their share.
    pub fn is_left_out_by_share(&self) -> bool {
        self.left_out_by_share
    }

    /// Take the alleles that would count if a condition on this column stood beside the others.
    /// See [`only_carried`](Self::only_carried).
    #[must_use]
    pub fn beside(mut self, column: Column) -> Self {
        self.beside = Some(column);
        if self.left_out_by_share {
            return self;
        }
        self.looks_up |= column.reply_field().is_some();
        self.only_carried = only_carried(&self.filter, self.looks_up, &self.samples);
        self
    }

    /// The filter itself.
    pub fn filter(&self) -> &Filter<Column> {
        &self.filter
    }

    /// The place of the sample that is read.
    pub fn sample(&self) -> Option<usize> {
        self.samples.first().copied()
    }

    /// Frequency and classification questions can eliminate a candidate before asking
    /// for its gene. Transcript questions already need names in the first reply.
    pub(crate) fn before_gene(&self) -> bool {
        self.pairs.is_some() && self.looks_up && !self.reads_transcripts()
    }

    /// Whether any condition needs a lookup.
    pub fn looks_up(&self) -> bool {
        self.looks_up || self.pairs.is_some()
    }

    /// Whether only the alleles that the sample carries count. That is so for a filter that looks
    /// something up and reads a sample, unless it asks for `genotype = ref`, `missing` or `any`.
    pub fn only_carried(&self) -> bool {
        self.only_carried
    }

    /// Whether a condition compares the text of a ClinVar classification.
    pub fn reads_classifications(&self) -> bool {
        self.wider.is_some()
    }

    /// Whether [`decide`](Self::decide) needs a reply with all of an allele's transcripts, because
    /// a condition names one. It then finds a transcript that the output wouldn't show.
    pub fn needs_every_transcript(&self) -> bool {
        self.filter.names(&|column| column == Column::Transcript)
    }

    /// Whether a condition reads something that belongs to a transcript, so that an allele's
    /// transcripts may have different answers.
    pub fn reads_transcripts(&self) -> bool {
        reads_transcripts(&self.filter)
    }

    /// The parts of an annotation reply that the conditions need, and the column that stands
    /// [`beside`](Self::beside) them.
    pub fn reply_fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        for column in COLUMNS.iter().map(|field| field.id) {
            let is_read = |named| named == column;
            if (self.filter.names(&is_read) || self.beside.is_some_and(is_read))
                && let Some(field) = column.reply_field()
                && !fields.contains(&field)
            {
                fields.push(field);
                if column == Column::Consequence {
                    fields.push("names.so_terms");
                }
            }
        }
        if self.pairs.is_some() && !fields.contains(&"names.gene") {
            fields.push("names.gene");
        }
        if self.unsaid.is_some() {
            fields.push("gnomad.reason");
        }
        fields
    }

    /// The filter line that finds the alleles of which [`unsaid`](Self::unsaid) says why gnomAD
    /// can't tell how common they are, and whether it is known to find others too. None if no
    /// condition asks how common a variant is.
    pub fn finds_unsaid(&self) -> Option<(&str, bool)> {
        let unsaid = self.unsaid.as_ref()?;
        Some((&unsaid.finds, unsaid.finds_others))
    }

    /// Why gnomAD can't tell how common this allele is, if it can't and the allele meets every
    /// step that asks nothing of gnomAD.
    pub fn unsaid<'a, 'r>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: &'r AnnotationResult,
    ) -> Option<&'r str> {
        let unsaid = self.unsaid.as_ref()?;
        let reason = cannot_say(reply, unsaid.compares)?;
        if self.counts(allele) != Answer::Yes {
            return None;
        }
        let (others, _) =
            self.reply(reply)
                .pairs_by_step(&unsaid.others, &|c| allele.value(c), &|_| false);
        (others == Pairs::same(Answer::Yes)).then_some(reason)
    }

    /// What the file says about each alternate allele, in order.
    pub fn screen(&self, row: &Row<'_>) -> Vec<Screened> {
        self.screen_row(row.with_sample(self.sample()))
    }

    /// The same for the alleles of a row that may be kept in another form than a [`Row`].
    pub(super) fn screen_row<'a>(
        &self,
        alleles: impl Iterator<Item = impl AlleleValues<'a>>,
    ) -> Vec<Screened> {
        let mut screened: Vec<_> = alleles.map(|a| self.screen_allele(&a)).collect();
        let (no, row) = (Answer::No.into(), super::family::hits::Side::Row);
        if screened.iter().filter(|one| one.outlook != no).count() < 2 {
            for one in &mut screened {
                if one.origin.is_some_and(|origin| origin.side == row) {
                    (one.origin, one.outlook) = (None, no);
                }
            }
        }
        screened
    }

    /// What the file says about this allele.
    pub fn screen_allele<'a>(&self, allele: &impl AlleleValues<'a>) -> Screened {
        if self.left_out_by_share {
            let outlook = match self.left_out(allele, Source::File) {
                Answer::Unknown => Outlook::YES_OR_NO,
                answer => answer.into(),
            };
            return Screened {
                origin: None,
                outlook,
                not_carried: false,
                doubts: Doubts::NONE,
                steps: 0,
            };
        }
        let (raw, steps) = self
            .filter
            .outlook_by_step(&|c| c.reply_field().is_none().then(|| allele.value(c)));
        let counts =
            (self.looks_up && raw.settled() != Some(Answer::No)).then(|| self.counts(allele));
        let outlook = counts.map_or(raw, |c| raw.and(c.into()));
        let steps = if counts.is_none_or(|c| c == Answer::Yes) {
            steps
        } else {
            0
        };
        let origin = self.pairs.and_then(|trio| trio.origin(allele));
        let outlook = if self.pairs.is_some() && origin.is_none() {
            Answer::No.into()
        } else {
            outlook
        };
        Screened {
            origin,
            outlook,
            not_carried: counts == Some(Answer::No) && allele.is_alternate(),
            doubts: if self.shares.is_empty() {
                Doubts::NONE
            } else {
                self.file_doubts(allele)
            },
            steps,
        }
    }

    /// The answer for the allele in this place, counting from 0, once it has been looked up.
    /// `reply` is none if the lookup was refused, failed or wasn't possible.
    pub fn decide(&self, row: &Row<'_>, place: usize, reply: Option<&AnnotationResult>) -> Answer {
        let allele = row.with_sample(self.sample()).nth(place);
        allele.map_or(Answer::Unknown, |allele| self.decide_allele(&allele, reply))
    }

    /// The same for an allele that may be kept in another form than a [`Row`].
    pub fn decide_allele<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: Option<&AnnotationResult>,
    ) -> Answer {
        self.decide_by_step(allele, reply).0
    }

    /// The same, and how many of the filter's [steps](Filter::steps), from the first, hold.
    pub fn decide_by_step<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: Option<&AnnotationResult>,
    ) -> (Answer, usize) {
        let (answer, steps, _) = self.decide_reply(allele, reply, false);
        (answer, steps)
    }

    /// The answer for a line that shows only this transcript, with the ClinVar records in `reply`.
    /// One that the variant doesn't reach is no transcript at all: a condition on it isn't met,
    /// and the others are answered as usual.
    pub fn decide_line<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: &AnnotationResult,
        transcript: Option<&TranscriptName>,
    ) -> Answer {
        let reply = Reply::of_transcript(
            reply,
            transcript.filter(|row| !no_overlap(row)),
            self.has_names,
        );
        self.eval_source(allele, Source::Reply(&reply), false).0
    }

    /// Every transcript in the reply that meets the filter by itself, as its gene and its name. The
    /// name is none for a gene that has no canonical transcript, when only those were asked for.
    pub fn matching_transcripts<'a, 'r>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: &'r AnnotationResult,
    ) -> Vec<(&'r str, Option<&'r str>)> {
        let each = self.reply(reply).each_name().filter(|(_, alone)| {
            self.eval_source(allele, Source::Reply(alone), false).0 == Answer::Yes
        });
        each.map(|(name, _)| name).collect()
    }

    /// The ClinVar classification that is all that keeps this allele out: it holds one that the
    /// filter asks for among others, or it is close to one, as a conflicting one is to
    /// `Pathogenic`. Only for an allele that [`decide`](Self::decide) leaves out.
    pub fn near_miss<'r>(
        &self,
        row: &Row<'_>,
        place: usize,
        reply: &'r AnnotationResult,
    ) -> Option<&'r str> {
        let allele = row.with_sample(self.sample()).nth(place)?;
        Some(self.near_miss_allele(&allele, reply)?.text)
    }

    /// The same for an allele that may be kept in another form than a [`Row`], and the field that
    /// the classification belongs to.
    pub fn near_miss_allele<'a, 'r>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: &'r AnnotationResult,
    ) -> Option<NearMiss<'r>> {
        let wider = self.wider.as_ref()?;
        if self.counts(allele) != Answer::Yes {
            return None;
        }
        let in_file = |column| allele.value(column);
        self.reply(reply).near_miss(&self.filter, wider, &in_file)
    }

    /// Where ClinVar has an allele that the filter leaves out only because ClinVar has no record of
    /// its own for it.
    pub fn other_record<'a>(
        &self,
        allele: &impl AlleleValues<'a>,
        reply: &AnnotationResult,
    ) -> Option<OtherRecord> {
        if self.left_out_by_share
            || self.pairs.is_some()
            || self.decide_allele(allele, Some(reply)) != Answer::No
            || self.counts(allele) != Answer::Yes
        {
            return None;
        }
        self.reply(reply)
            .other_record(&self.filter, &|column| allele.value(column))
    }

    pub(super) fn reply<'r>(&self, result: &'r AnnotationResult) -> Reply<'r> {
        Reply::new(result, self.has_names)
    }

    /// Whether the allele may match a filter that looks something up.
    pub(super) fn counts<'a>(&self, allele: &impl AlleleValues<'a>) -> Answer {
        if !allele.is_alternate() {
            Answer::No
        } else if self.only_carried {
            allele.is_carried()
        } else {
            Answer::Yes
        }
    }
}

impl<'a> Row<'a> {
    /// The alternate alleles in order, with the values of the sample in this place.
    pub fn with_sample<'r>(
        &'r self,
        sample: Option<usize>,
    ) -> impl Iterator<Item = impl AlleleValues<'a> + use<'a, 'r>> + use<'a, 'r> {
        let sample = sample.map(|place| self.sample(place));
        self.alleles().enumerate().map(move |(index, alt)| Allele {
            row: self,
            alt,
            place: index + 1,
            sample,
        })
    }
}

/// Whether a condition reads something that belongs to a transcript.
pub(super) fn reads_transcripts(filter: &Filter<Column>) -> bool {
    filter.names(&|column| {
        matches!(
            column,
            Column::Gene | Column::Consequence | Column::Transcript | Column::Protein
        )
    })
}

fn is_classification(column: Column) -> bool {
    matches!(column, Column::ClinVar | Column::ClinVarTumor)
}

fn only_carried(filter: &Filter<Column>, looks_up: bool, samples: &[usize]) -> bool {
    let is_genotype = |column| column == Column::Genotype;
    looks_up && !samples.is_empty() && !filter.asks_for(&is_genotype, &[NO_COPY, ANY, MISSING])
}
