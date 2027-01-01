//! The fields a filter line can name in a VCF, and the values that the file itself holds.

use super::super::filter::{Answer, Field, Kind, Owner, Value, number};
use super::super::tumor::{USES, filter_word};
use super::frequency::{ANSWERS, COMPARED, GROUPS};
use super::header::strip_chr_prefix;
use super::present::WITHOUT;
use super::reply::{
    CONSEQUENCES, INHERITED_ORDER, INHERITED_TERMS, TUMOR_ORDER, TUMOR_TERMS, bare_protein,
    consequence_word, covered_consequences,
};
use super::{FamilyWord, Role, Row, Sample, Trio};
use std::borrow::Cow;
use std::iter;

/// The genotype of an allele that the sample has no copy of.
pub const NO_COPY: &str = "ref";

/// Something a filter can ask about an allele in a VCF.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Column {
    /// FILTER is PASS.
    Pass,
    /// The names in FILTER.
    Filter,
    /// The sample's DP, or the reads of all alleles.
    Depth,
    /// The sample's GQ.
    GenotypeQuality,
    /// The sample's GT.
    Genotype,
    /// The allele's share of the sample's reads.
    AlleleFraction,
    /// The same as the caller states it: AF, VAF or FREQ.
    CallerFraction,
    /// Whether the caller passed this change as somatic.
    CallerSomatic,
    /// The same once the paired caller is known.
    Somatic(super::Caller),
    /// How many of the sample's reads show the allele.
    AltReads,
    /// QUAL.
    Quality,
    /// CHROM.
    Chromosome,
    /// POS.
    Position,
    /// The names in ID.
    Id,
    /// REF.
    Ref,
    /// The allele itself.
    Alt,
    /// The gene of a transcript.
    Gene,
    /// What the change does on a transcript.
    Consequence,
    /// The transcript itself.
    Transcript,
    /// The change in the protein.
    Protein,
    /// ClinVar's inherited classification.
    ClinVar,
    /// ClinVar's somatic clinical impact and oncogenicity classifications.
    ClinVarTumor,
    /// What that tumor tier is about.
    ClinVarTumorUse,
    /// The review stars of ClinVar's inherited classification.
    ClinVarStars,
    /// The review stars of ClinVar's somatic clinical impact and oncogenicity classifications.
    ClinVarTumorStars,
    /// ClinVar's VariationID.
    ClinVarId,
    /// gnomAD's answer.
    Gnomad,
    /// Short for `gnomad_max_af < 0.01 or gnomad_max_an < 2000` (leaves out Finnish, Ashkenazi
    /// Jewish and remaining people).
    Rare,
    /// The highest frequency among gnomAD's large groups.
    GnomadMaxAf,
    /// The group with that frequency.
    GnomadMaxGroup,
    /// The alleles that gnomAD read in that group.
    GnomadMaxAn,
    /// The highest frequency across all nine groups with at least 2,000 alleles.
    GnomadAnyGroupAf,
    /// The group with that frequency, when positive.
    GnomadAnyGroup,
    /// gnomAD's frequency in everybody.
    GnomadAf,
    /// People with two copies in gnomAD.
    GnomadHom,
    /// People with one X or Y in gnomAD who have it there.
    GnomadHemi,
    /// The highest frequency among the groups that gnomAD leaves out of its highest.
    GnomadLeftOutAf,
    /// A value of the person with this role, before the file says who that is.
    Of(Role, Reading),
    /// The same once the file is known: the value of the sample in this place, counting from 0.
    At(Role, usize, Reading),
    /// What a child has from its parents, before the file says who they are.
    Family(FamilyWord),
    /// The same once the file is known.
    Trio(FamilyWord, Trio),
}

/// A value that belongs to a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reading {
    /// DP, or the reads of all alleles.
    Depth,
    /// GQ.
    GenotypeQuality,
    /// GT.
    Genotype,
    /// The allele's share of the reads.
    AlleleFraction,
    /// The same as the caller states it.
    CallerFraction,
    /// How many reads show the allele.
    AltReads,
}

impl Reading {
    /// The column with this value of the chosen sample.
    pub fn column(self) -> Column {
        match self {
            Self::Depth => Column::Depth,
            Self::GenotypeQuality => Column::GenotypeQuality,
            Self::Genotype => Column::Genotype,
            Self::AlleleFraction => Column::AlleleFraction,
            Self::CallerFraction => Column::CallerFraction,
            Self::AltReads => Column::AltReads,
        }
    }

    /// Whose value it can be in a filter, by the word before the dot.
    const fn owners(self) -> [Owner<Column>; 5] {
        const fn owner(
            role: Role,
            also: &'static [&'static str],
            reading: Reading,
        ) -> Owner<Column> {
            Owner {
                name: role.name(),
                also,
                id: Column::Of(role, reading),
            }
        }
        [
            owner(
                Role::Child,
                &["proband", "kid", "son", "daughter", "index"],
                self,
            ),
            owner(Role::Father, &["dad", "paternal"], self),
            owner(Role::Mother, &["mom", "mum", "maternal"], self),
            owner(Role::Tumor, &["tumour", "cancer"], self),
            owner(Role::Normal, &["germline", "control", "blood"], self),
        ]
    }
}

static DEPTHS: [Owner<Column>; 5] = Reading::Depth.owners();
static QUALITIES: [Owner<Column>; 5] = Reading::GenotypeQuality.owners();
static GENOTYPES: [Owner<Column>; 5] = Reading::Genotype.owners();
static FRACTIONS: [Owner<Column>; 5] = Reading::AlleleFraction.owners();
static CALLER_FRACTIONS: [Owner<Column>; 5] = Reading::CallerFraction.owners();
static ALT_READS: [Owner<Column>; 5] = Reading::AltReads.owners();

impl Column {
    /// The word that a filter knows it by.
    pub fn name(self) -> &'static str {
        let field = COLUMNS.iter().find(|field| self.is_of(field.id));
        field.map_or("", |field| field.name)
    }

    /// Where a ClinVar classification stands in a list of them: from the most serious to benign,
    /// and then all others by name. None for the other fields, whose values have no fixed order.
    pub fn place_in_list(self, text: &str) -> Option<(usize, String)> {
        let order = match self {
            Self::ClinVar => INHERITED_ORDER,
            Self::ClinVarTumor => TUMOR_ORDER,
            _ => return None,
        };
        let place = order
            .iter()
            .position(|term| term.eq_ignore_ascii_case(text));
        Some((place.unwrap_or(order.len()), text.to_lowercase()))
    }

    /// Whether this is that value of a person, before or after the file says who it is.
    pub(super) fn is_of(self, value: Self) -> bool {
        match (self, value) {
            (Self::At(role, _, reading), Self::Of(of, wanted)) => (role, reading) == (of, wanted),
            (Self::Somatic(_), Self::CallerSomatic) => true,
            (Self::Trio(word, _), Self::Family(wanted)) => word == wanted,
            _ => self == value,
        }
    }

    /// Whether the value belongs to a sample, so that a file with several needs a choice.
    pub fn is_sample(self) -> bool {
        matches!(
            self,
            Self::Depth
                | Self::GenotypeQuality
                | Self::Genotype
                | Self::AlleleFraction
                | Self::CallerFraction
                | Self::AltReads
        )
    }

    /// Whether results can be sorted by it. The others have no order that people agree on.
    pub fn sorts(self) -> bool {
        matches!(
            self,
            Self::Depth
                | Self::GenotypeQuality
                | Self::AlleleFraction
                | Self::CallerFraction
                | Self::AltReads
                | Self::Quality
                | Self::Chromosome
                | Self::Position
                | Self::Gene
                | Self::ClinVarStars
                | Self::ClinVarTumorStars
                | Self::ClinVarId
                | Self::GnomadMaxAf
                | Self::GnomadMaxAn
                | Self::GnomadAnyGroupAf
                | Self::GnomadAf
                | Self::GnomadHom
                | Self::GnomadHemi
                | Self::GnomadLeftOutAf
        )
    }

    /// The header of the table's column with this value, if it isn't the field's name.
    pub(super) fn header(self) -> Option<&'static str> {
        match self {
            Self::Family(FamilyWord::TwoHits) => Some("matched"),
            Self::Chromosome => Some("chrom"),
            Self::Position => Some("pos"),
            Self::Protein => Some("protein.hgvs_p"),
            Self::ClinVarId => Some("clinvar.records.variant_id"),
            _ => None,
        }
    }

    pub(crate) fn two_hits(self) -> bool {
        matches!(
            self,
            Self::Family(FamilyWord::TwoHits) | Self::Trio(FamilyWord::TwoHits, _)
        )
    }

    /// The part of an annotation reply that holds the value, unless the file does.
    pub fn reply_field(self) -> Option<&'static str> {
        match self {
            Self::Gene | Self::Family(FamilyWord::TwoHits) | Self::Trio(FamilyWord::TwoHits, _) => {
                Some("names.gene")
            }
            Self::Consequence => Some("names.consequence"),
            Self::Transcript => Some("names.transcript"),
            Self::Protein => Some("names.protein.hgvs_p"),
            Self::ClinVar | Self::ClinVarTumor => Some("clinvar.records.classifications.text"),
            // A service from before the uses doesn't know a name for them alone.
            Self::ClinVarTumorUse => Some("clinvar.records.classifications"),
            Self::ClinVarStars | Self::ClinVarTumorStars => {
                Some("clinvar.records.classifications.review_status")
            }
            Self::ClinVarId => Some("clinvar.records.variant_id"),
            Self::Gnomad => Some("gnomad.status"),
            Self::Rare
            | Self::GnomadMaxAf
            | Self::GnomadMaxGroup
            | Self::GnomadMaxAn
            | Self::GnomadAnyGroupAf
            | Self::GnomadAnyGroup
            | Self::GnomadLeftOutAf => Some("gnomad.groups"),
            Self::GnomadAf => Some("gnomad.frequency"),
            Self::GnomadHom => Some("gnomad.homozygotes"),
            Self::GnomadHemi => Some("gnomad.hemizygotes"),
            _ => None,
        }
    }
}

const fn field(
    id: Column,
    name: &'static str,
    kind: Kind,
    also: &'static [&'static str],
    meaning: &'static str,
    example: &'static str,
) -> Field<Column> {
    Field {
        id,
        name,
        kind,
        meaning,
        example,
        also,
        plain: |text| text,
        covers: |_| &[],
        without: &[],
        owners: &[],
    }
}

/// Every field a filter line can name in a VCF.
pub static COLUMNS: &[Field<Column>] = &[
    field(
        Column::Pass,
        "pass",
        Kind::Flag,
        &["passed"],
        "FILTER is PASS. Missing when it is a dot, because no filter was run.",
        "pass",
    ),
    field(
        Column::Filter,
        "filter",
        Kind::Text,
        &["filters"],
        "Any name in the FILTER column, such as PASS. Missing when it is a dot.",
        "not filter = LowQual",
    ),
    Field {
        owners: &DEPTHS,
        ..field(
            Column::Depth,
            "depth",
            Kind::Number,
            &["dp", "coverage", "reads"],
            "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.",
            "depth >= 20",
        )
    },
    Field {
        owners: &QUALITIES,
        ..field(
            Column::GenotypeQuality,
            "gq",
            Kind::Number,
            &["genotype_quality"],
            "The sample's genotype quality (GQ).",
            "gq >= 30",
        )
    },
    Field {
        owners: &GENOTYPES,
        ..field(
            Column::Genotype,
            "genotype",
            Kind::Choice(&["het", "hom", "ref", "any"]),
            &["gt"],
            "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.",
            "genotype in (het, hom)",
        )
    },
    Field {
        owners: &FRACTIONS,
        ..field(
            Column::AlleleFraction,
            "allele_fraction",
            Kind::Number,
            &["af", "vaf", "ab", "fraction"],
            "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.",
            "allele_fraction >= 0.2",
        )
    },
    Field {
        owners: &CALLER_FRACTIONS,
        ..field(
            Column::CallerFraction,
            "caller_fraction",
            Kind::Number,
            &["caller_af", "caller_vaf", "stated_fraction"],
            "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.",
            "caller_fraction >= 0.2",
        )
    },
    field(
        Column::CallerSomatic,
        "caller_somatic",
        Kind::Flag,
        &[],
        "The caller passed this change as somatic in a tumor and normal pair. Reads Mutect2 or DRAGEN FILTER, Strelka2 SOMATIC, VarDict STATUS or VarScan2 SS. Filtered calls give no. Use caller_somatic = missing when the header or the row cannot tell.",
        "caller_somatic",
    ),
    Field {
        owners: &ALT_READS,
        ..field(
            Column::AltReads,
            "alt_reads",
            Kind::Number,
            &["ad", "alt_depth", "supporting_reads", "ao"],
            "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.",
            "alt_reads >= 5",
        )
    },
    field(
        Column::Family(FamilyWord::NewInChild),
        "new_in_child",
        Kind::Flag,
        &["de_novo", "denovo", "dnm"],
        "The child has this allele, on one copy or on two, and no parent who could pass it on does: neither of them, only the mother for a boy's X and for MT, only the father for Y. Needs the child and both parents. Unknown where a genotype that decides is missing. On autosomes, new_in_child and genotype = het asks for one copy only, as GATK and slivar do; it leaves out a boy's single copy on X or Y and a homoplasmic call on MT, which read as hom.",
        "new_in_child and well_read",
    ),
    field(
        Column::Family(FamilyWord::BothCopies),
        "both_copies",
        Kind::Flag,
        &["recessive", "autosomal_recessive", "hom_recessive"],
        "The child has two copies of this allele, one from each parent, and each parent has one. No on X, except on the ends that Y has too, and on Y and MT. Needs the child and both parents.",
        "both_copies and well_read",
    ),
    field(
        Column::Family(FamilyWord::XFromMother),
        "x_from_mother",
        Kind::Flag,
        &["x_linked", "xlinked", "x_recessive", "hemizygous"],
        "A boy has this allele on X, his mother has one copy and his father none. Needs the child and both parents, and the child's sex.",
        "x_from_mother and well_read",
    ),
    field(
        Column::Family(FamilyWord::TwoHits),
        "two_hits",
        Kind::Flag,
        &[],
        "Two different changes in one gene on opposite copies in the child. Both must pass the other conditions. Needs the gene from a lookup, and two changes at one place (1/2), transmission from different parents or opposite phase within one PS.",
        "pass and two_hits",
    ),
    field(
        Column::Family(FamilyWord::WellRead),
        "well_read",
        Kind::Flag,
        &["high_quality", "hq", "confident"],
        "The readings of the child and both parents are good, whatever else the filter asks. Only the mother isn't asked on Y, because she has none. Quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80% of the reads for one of two copies, and for a single X or Y more than 75%, or more than 30% if it is new in the child. At most one read in all of those called without the allele. Slivar differs in places, and docs/details.md says where and why.",
        "new_in_child and well_read",
    ),
    field(
        Column::Quality,
        "quality",
        Kind::Number,
        &["qual"],
        "The QUAL column.",
        "quality >= 30",
    ),
    Field {
        plain: chromosome,
        ..field(
            Column::Chromosome,
            "chromosome",
            Kind::Text,
            &["chrom", "chr", "contig"],
            "The CHROM column. 17 and chr17 are the same, and so are M and MT.",
            "chromosome in (17, X)",
        )
    },
    field(
        Column::Position,
        "position",
        Kind::Number,
        &["pos", "start"],
        "The POS column, where the row starts. A range includes both ends.",
        "chromosome = 17 and position in 7668000..7688000",
    ),
    field(
        Column::Id,
        "id",
        Kind::Text,
        &["rsid"],
        "Any name in the ID column. A row without one is kept by not id = rs1 and found by id = missing.",
        "id in (rs113488022, rs28934578)",
    ),
    field(
        Column::Ref,
        "ref",
        Kind::Text,
        &["reference"],
        "The REF column.",
        "ref = G",
    ),
    field(
        Column::Alt,
        "alt",
        Kind::Text,
        &["allele", "alternate"],
        "This alternate allele. Put one such as \"<DEL>\" in quotes.",
        "alt in (A, T)",
    ),
    field(
        Column::Gene,
        "gene",
        Kind::Text,
        &["symbol", "hgnc"],
        "Looked up. The gene symbol of a transcript. A filter also matches the current symbol when the service supplies it.",
        "gene in (BRCA1, BRCA2)",
    ),
    Field {
        plain: consequence_word,
        covers: covered_consequences,
        ..field(
            Column::Consequence,
            "consequence",
            Kind::Choice(CONSEQUENCES),
            &["effect", "impact", "csq", "so_terms"],
            "Looked up. The main effect on a transcript. A filter also matches every reported effect by word, Sequence Ontology name or code, such as splice_region, splice_region_variant or SO:0001630. unknown finds variants whose lookup was refused, failed or skipped, distinct from missing where the service returned none. A variant can match consequence = missense (or missing) and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match rather than a variant the filter couldn't judge (alleles_unknown).",
            "gene = TP53 and consequence in (missense, nonsense)",
        )
    },
    field(
        Column::Transcript,
        "transcript",
        Kind::Text,
        &["refseq", "feature"],
        "Looked up. A transcript, with or without its version. A filter that names one looks at every transcript of the variant. Any other looks at those that --transcripts asks for: the canonical one of each gene unless you say otherwise, and all of them for a gene that has none.",
        "transcript = NM_000546",
    ),
    Field {
        plain: bare_protein,
        ..field(
            Column::Protein,
            "protein",
            Kind::Text,
            &["hgvs_p", "amino_acid"],
            "Looked up. The change in the protein. V600E, Val600Glu and \"p.(Val600Glu)\" are the same.",
            "gene = BRAF and protein = V600E",
        )
    },
    Field {
        without: WITHOUT,
        ..field(
            Column::ClinVar,
            "clinvar",
            Kind::Terms(INHERITED_TERMS),
            &["classification", "significance", "clnsig", "germline"],
            "Looked up. The whole text of ClinVar's classification for inherited disease. ClinVar joins several terms with / or ; as in \"Pathogenic/Likely pathogenic\". Their order doesn't matter, and Likely_pathogenic works too. = and in compare the whole text. has finds one of its terms, alone or with others, and \"Pathogenic, low penetrance\" counts as Pathogenic too. A variant that ClinVar doesn't list is kept by not clinvar = \"Benign\" and found by clinvar = missing. So is one that ClinVar lists only together with others or as a haplotype, because it has no classification of its own. The summary counts those that a filter leaves out for that. The words for no value split missing into its reasons, as in clinvar = \"No record\". \"None found\" stands for that if the service can't tell whether ClinVar has the variant in another record, and then nobody can judge \"No record\". \"No classification\" is a record without an inherited one.",
            "clinvar has (\"Pathogenic\", \"Likely pathogenic\")",
        )
    },
    Field {
        without: WITHOUT,
        ..field(
            Column::ClinVarTumor,
            "clinvar_tumor",
            Kind::Terms(TUMOR_TERMS),
            &["somatic", "oncogenicity", "oncogenic"],
            "Looked up. The whole text of ClinVar's somatic clinical impact or oncogenicity classification, or with has one of its terms. The words for no value are those of clinvar, and \"No classification\" is a record without one for tumors.",
            "clinvar_tumor = \"Oncogenic\"",
        )
    },
    Field {
        plain: filter_word,
        ..field(
            Column::ClinVarTumorUse,
            "clinvar_tumor_use",
            Kind::Choice(USES),
            &["assertion_type", "tumor_use", "somatic_use"],
            "Looked up. What the tier in clinvar_tumor is about. A tier can have several uses, and this finds any of them. The kinds diagnosis, outlook and therapy find every use of their kind. Resistance to a drug has as high a tier as response to one, so name the use if it matters. A lower tier's uses aren't here. It is missing for a variant without a tier, and unknown if the service doesn't say.",
            "clinvar_tumor_use = \"resistance to a drug\"",
        )
    },
    field(
        Column::ClinVarStars,
        "clinvar_stars",
        Kind::Number,
        &["stars", "review_status"],
        "Looked up. ClinVar's review stars, 0 to 4, for the inherited classification.",
        "clinvar_stars >= 2",
    ),
    field(
        Column::ClinVarTumorStars,
        "clinvar_tumor_stars",
        Kind::Number,
        &["tumor_stars", "somatic_stars", "oncogenicity_stars"],
        "Looked up. ClinVar's review stars, 0 to 4, for the somatic clinical impact and the oncogenicity classification. If a record has both, a filter and a sort use the higher number, so with clinvar_tumor = \"Oncogenic\" it may be the clinical impact one's. A table shows both, in the order of clinvar_tumor, as in 2&1.",
        "clinvar_tumor_stars >= 1",
    ),
    field(
        Column::ClinVarId,
        "clinvar_id",
        Kind::Number,
        &["variation_id", "variant_id", "vcv"],
        "Looked up. ClinVar's VariationID.",
        "clinvar_id = 13961",
    ),
    field(
        Column::Gnomad,
        "gnomad",
        Kind::Choice(ANSWERS),
        &["gnomad_status"],
        "Looked up. What gnomAD's exomes say about the variant. seen: somebody has it. zero: gnomAD lists it, but no reading of it passed the checks. not_seen: gnomAD checked this spot well in many people and saw it in none. not_covered: gnomAD can't say, for example because it read hardly anyone here, so all of its numbers are missing. For zero and not_seen, every frequency and every number of people is 0, except gnomad_max_af on zero and gnomad_any_group_af on zero. Both need a large enough group to report 0.",
        "gnomad in (zero, not_seen)",
    ),
    field(
        Column::Rare,
        "rare",
        Kind::Flag,
        &[],
        "Looked up. Short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs.",
        "rare and pass",
    ),
    field(
        Column::GnomadMaxAf,
        "gnomad_max_af",
        Kind::Number,
        &[
            "grpmax",
            "popmax",
            "gnomad_grpmax",
            "gnomad_popmax",
            "max_af",
            "maf",
            "frequency",
        ],
        "Looked up. The highest frequency, from 0 to 1, among gnomAD's groups with at least 2,000 alleles, or among the smaller ones if no group that large has a frequency. Then it is missing, not 0, if nobody in the smaller ones has the variant. It can differ from the highest group on gnomAD's site, which may be one of a few people. Finnish, Ashkenazi Jewish and remaining people don't count here, as at gnomAD: see gnomad_left_out_af.",
        "gnomad_max_af < 0.01",
    ),
    field(
        Column::GnomadMaxGroup,
        "gnomad_max_group",
        Kind::Choice(COMPARED),
        &["grpmax_group", "popmax_group"],
        "Looked up. The group with the frequency in gnomad_max_af: African and African American (afr), Admixed American (amr), East Asian (eas), Middle Eastern (mid), non-Finnish European (nfe) or South Asian (sas). Missing if none of them has the variant.",
        "gnomad_max_group = afr",
    ),
    field(
        Column::GnomadMaxAn,
        "gnomad_max_an",
        Kind::Number,
        &["grpmax_an", "popmax_an", "gnomad_an", "allele_number"],
        "Looked up. The alleles that gnomAD read in that group. Under 2,000, a high frequency can come from a few people. Missing if none of the groups has the variant.",
        "gnomad_max_af < 0.01 or gnomad_max_an < 2000",
    ),
    field(
        Column::GnomadAnyGroupAf,
        "gnomad_any_group_af",
        Kind::Number,
        &[],
        "Looked up. The highest frequency, from 0 to 1, across all nine gnomAD groups with at least 2,000 alleles each, including the three that rare leaves out. Missing if none that large reports a frequency. Always 0 for not_seen.",
        "gnomad_any_group_af < 0.01",
    ),
    field(
        Column::GnomadAnyGroup,
        "gnomad_any_group",
        Kind::Choice(GROUPS),
        &[],
        "Looked up. The group with the frequency in gnomad_any_group_af. A tie favors a group that rare counts over Finnish (fin), Ashkenazi Jewish (asj) or remaining people (remaining). Missing for a zero or missing frequency.",
        "gnomad_any_group = asj",
    ),
    field(
        Column::GnomadAf,
        "gnomad_af",
        Kind::Number,
        &["population_af", "population_frequency"],
        "Looked up. The frequency among all alleles that gnomAD read, from 0 to 1. A variant can be common in one group and rare here.",
        "gnomad_af < 0.001",
    ),
    field(
        Column::GnomadHom,
        "gnomad_hom",
        Kind::Number,
        &["homozygotes", "nhomalt", "gnomad_nhomalt"],
        "Looked up. The people in gnomAD who have the variant on both copies. People with one X or one Y aren't among them: see gnomad_hemi.",
        "gnomad_hom = 0",
    ),
    field(
        Column::GnomadHemi,
        "gnomad_hemi",
        Kind::Number,
        &["hemizygotes", "gnomad_hemizygotes"],
        "Looked up. The people in gnomAD with one X or one Y who have the variant on it. Missing for a variant seen on another chromosome, or in the ends that X and Y share, so add or gnomad_hemi = missing to keep those.",
        "gnomad_hemi < 5 or gnomad_hemi = missing",
    ),
    field(
        Column::GnomadLeftOutAf,
        "gnomad_left_out_af",
        Kind::Number,
        &["gnomad_fin_af", "gnomad_asj_af"],
        "Looked up. The highest frequency among the groups that gnomAD leaves out of its highest one: Finnish, Ashkenazi Jewish and remaining people.",
        "gnomad_max_af < 0.01 and gnomad_left_out_af < 0.05",
    ),
];

pub(super) struct Allele<'a, 'r> {
    pub(super) row: &'r Row<'a>,
    pub(super) alt: &'a str,
    /// Its number in GT, where 0 is the reference.
    pub(super) place: usize,
    pub(super) sample: Option<Sample<'a>>,
}

impl<'a, 'r> Allele<'a, 'r> {
    /// The alternate allele in this place, counting from 0, and the sample in that one.
    pub(super) fn at(row: &'r Row<'a>, place: usize, sample: Option<usize>) -> Self {
        Self {
            row,
            alt: row.alleles().nth(place).unwrap_or("."),
            place: place + 1,
            sample: sample.map(|sample| row.sample(sample)),
        }
    }

    /// The same allele with the values of the sample in this place.
    fn of(&self, place: usize) -> Self {
        Self {
            row: self.row,
            alt: self.alt,
            place: self.place,
            sample: Some(self.row.sample(place)),
        }
    }

    /// The value in the file as text, and a number as it is written there. Empty if it is missing.
    pub(super) fn text(&self, column: Column) -> String {
        let sample = |key| self.sample.as_ref().and_then(|sample| sample.get(key));
        match self.value(column) {
            Value::Missing | Value::Unknown | Value::Without { .. } => String::new(),
            Value::Flag(flag) => flag.to_string(),
            Value::Text(text) => text.to_owned(),
            Value::Texts(texts) => texts.join(";"),
            Value::Number(number) => {
                if let Column::At(_, place, reading) = column {
                    return self.of(place).text(reading.column());
                }
                let written = match column {
                    Column::Depth => sample("DP").map(Cow::Borrowed),
                    Column::GenotypeQuality => sample("GQ").map(Cow::Borrowed),
                    Column::Quality => Some(Cow::Borrowed(self.row.quality)),
                    Column::AlleleFraction if self.reads().is_none() => self.stated_fraction(),
                    Column::CallerFraction => self.stated_fraction(),
                    _ => None,
                };
                written.map_or_else(|| number.to_string(), Cow::into_owned)
            }
        }
    }

    /// Whether the sample carries this allele. A row that says nothing about it doesn't count
    /// against the allele, and a genotype with an uncalled copy leaves it unknown.
    pub(super) fn is_carried(&self) -> Answer {
        match self.sample.filter(|sample| sample.has("GT")) {
            None => Answer::Yes,
            Some(_) => match self.value(Column::Genotype) {
                Value::Text(genotype) => (genotype != NO_COPY).into(),
                _ => Answer::Unknown,
            },
        }
    }

    /// The value in the file. The columns that need a lookup have none.
    pub(super) fn value(&self, column: Column) -> Value<'a> {
        let row = self.row;
        let sample = |key| self.sample.as_ref().and_then(|sample| sample.get(key));
        let value = match column {
            Column::Trio(word, trio) => return trio.value(word, self),
            Column::Pass if matches!(row.filters, "" | ".") => None,
            Column::Pass => Some(Value::Flag(row.filters == "PASS")),
            Column::Filter => names(row.filters),
            Column::CallerSomatic => None,
            Column::Somatic(caller) => caller.somatic(row, self.place).map(Value::Flag),
            Column::Depth => self.depth().map(Value::Number),
            Column::GenotypeQuality => sample("GQ").and_then(number).map(Value::Number),
            Column::Genotype if self.sample.is_some_and(Sample::no_reads) => None,
            Column::Genotype => sample("GT")
                .and_then(|calls| self.genotype(calls))
                .map(Value::Text),
            Column::AlleleFraction => self.fraction().map(Value::Number),
            Column::CallerFraction => self
                .stated_fraction()
                .and_then(|stated| number(&stated))
                .map(Value::Number),
            Column::AltReads => self.alt_reads().map(Value::Number),
            Column::At(_, place, reading) => return self.of(place).value(reading.column()),
            Column::Quality => number(row.quality).map(Value::Number),
            Column::Chromosome => Some(Value::Text(chromosome(row.chrom))),
            Column::Position => Some(Value::Number(row.pos as f64)),
            // A dot here says that there is none, which is an answer. Elsewhere nothing was measured.
            Column::Id => names(row.id).or(Some(Value::Texts(Vec::new()))),
            Column::Ref => Some(Value::Text(row.ref_allele)),
            Column::Alt if self.alt == "." => Some(Value::Texts(Vec::new())),
            Column::Alt => Some(Value::Text(self.alt)),
            _ => Some(Value::Unknown),
        };
        value.unwrap_or(Value::Missing)
    }

    fn alternates(&self) -> usize {
        if self.row.alts == "." {
            0
        } else {
            self.row.alleles().count()
        }
    }

    /// None when any copy is uncalled or names an allele the row doesn't have.
    fn genotype(&self, calls: &str) -> Option<&'static str> {
        let highest = self.alternates();
        let (mut copies, mut here) = (0, 0);
        // VCF 4.4 allows a phasing mark before the first call.
        for call in calls
            .strip_prefix(['|', '/'])
            .unwrap_or(calls)
            .split(['|', '/'])
        {
            let place: usize = call.parse().ok().filter(|place| *place <= highest)?;
            copies += 1;
            here += usize::from(place == self.place);
        }
        Some(match here {
            0 => NO_COPY,
            _ if here == copies => "hom",
            _ => "het",
        })
    }

    /// The values under `key`, if there are as many as there should be. A list of another length
    /// can't say which value is this allele's.
    fn list(&self, key: &str, length: usize) -> Option<Vec<&'a str>> {
        let values: Vec<_> = self.sample.as_ref()?.get(key)?.split(',').collect();
        (values.len() == length).then_some(values)
    }

    /// The share that the caller itself states: AF or else VAF, if it is a number, or else
    /// VarScan2's FREQ.
    fn stated_fraction(&self) -> Option<Cow<'a, str>> {
        let stated = |key| {
            let values = self.list(key, self.alternates())?;
            let value = values.get(self.place - 1).copied();
            value.filter(|value| number(value).is_some())
        };
        let stated = stated("AF").or_else(|| stated("VAF"));
        stated.map(Cow::Borrowed).or_else(|| {
            let percent = self.only("FREQ")?.strip_suffix('%')?;
            hundredth(percent).map(Cow::Owned)
        })
    }

    /// The value under `key` that belongs to the row's one alternate allele. Where a row has
    /// several, a single value can't say whose it is.
    fn only(&self, key: &str) -> Option<&'a str> {
        let is_one = self.alternates() == 1;
        self.list(key, 1).filter(|_| is_one)?.pop()
    }

    /// The reads of the reference and of each alternate allele.
    fn reads(&self) -> Option<Vec<u32>> {
        if let Some(counts) = self.list("AD", self.alternates() + 1) {
            return counts.iter().map(|count| count.parse().ok()).collect();
        }
        self.varscan().or_else(|| self.strelka())
    }

    /// `VarScan2` writes the reads of the variant alone in AD, and the reference's in RD
    /// (<https://varscan.sourceforge.net/somatic-calling.html>).
    fn varscan(&self) -> Option<Vec<u32>> {
        let count = |key| self.only(key)?.parse().ok();
        Some(vec![count("RD")?, count("AD")?])
    }

    /// Strelka2 counts the reads of each base, and for an insertion or a deletion those of the
    /// reference in TAR and of the variant in TIR. The first number of each pair holds the reads
    /// that it trusts, which its guide takes for the share too
    /// (<https://github.com/Illumina/strelka/blob/v2.9.x/docs/userGuide/README.md>).
    fn strelka(&self) -> Option<Vec<u32>> {
        let trusted = |key| self.list(key, 2)?.first()?.parse().ok();
        let base = |allele| match allele {
            "A" => trusted("AU"),
            "C" => trusted("CU"),
            "G" => trusted("GU"),
            "T" => trusted("TU"),
            _ => None,
        };
        let alleles = iter::once(self.row.ref_allele).chain(self.row.alleles());
        let bases: Option<Vec<_>> = alleles.map(base).collect();
        // One pair for the whole row can't tell several alleles apart.
        bases.or_else(|| {
            (self.alternates() == 1)
                .then(|| Some(vec![trusted("TAR")?, trusted("TIR")?]))
                .flatten()
        })
    }

    /// DP, or the reads of all alleles where a file has none, such as one of GATK 3's `MuTect2`.
    fn depth(&self) -> Option<f64> {
        let sample = self.sample.as_ref()?;
        if sample.has("DP") {
            return sample.get("DP").and_then(number);
        }
        self.reads().map(|reads| total(&reads) as f64)
    }

    fn alt_reads(&self) -> Option<f64> {
        self.reads()?.get(self.place).copied().map(f64::from)
    }

    /// The same reads give the same share, whoever counted them. Where a file has no count, it is
    /// the share that the caller states.
    fn fraction(&self) -> Option<f64> {
        let Some(reads) = self.reads() else {
            return self.stated_fraction().and_then(|stated| number(&stated));
        };
        let total = total(&reads);
        (total > 0).then_some(share(*reads.get(self.place)?, total))
    }
}

/// All reads that show the reference or one of the row's alleles.
fn total(reads: &[u32]) -> u64 {
    reads.iter().copied().map(u64::from).sum()
}

/// A percentage as a share, with the same digits: `15.15` is `0.1515`. None if it isn't one.
fn hundredth(percent: &str) -> Option<String> {
    let (whole, rest) = percent.split_once('.').unwrap_or((percent, ""));
    let is_plain = !whole.is_empty() && [whole, rest].concat().bytes().all(|b| b.is_ascii_digit());
    let digits = is_plain.then(|| format!("{whole:0>3}{rest}"))?;
    let (ones, share) = digits.split_at(digits.len() - rest.len() - 2);
    let share = share.trim_end_matches('0');
    let ones = ones.trim_start_matches('0');
    let ones = if ones.is_empty() { "0" } else { ones };
    Some(if share.is_empty() {
        ones.to_owned()
    } else {
        format!("{ones}.{share}")
    })
}

/// The nearest `f64` to the true share, so `6` of `20` equals a typed `0.3` exactly.
#[expect(
    clippy::float_arithmetic,
    reason = "One division of whole numbers rounds the same way as reading the decimal"
)]
fn share(part: u32, total: u64) -> f64 {
    f64::from(part) / total as f64
}

/// The names in a column that puts semicolons between them.
fn names(column: &str) -> Option<Value<'_>> {
    match column {
        "" | "." => None,
        _ if column.contains(';') => Some(Value::Texts(column.split(';').collect())),
        _ => Some(Value::Text(column)),
    }
}

/// A chromosome's name without `chr`, and `MT` for the mitochondrial one.
pub(super) fn chromosome(name: &str) -> &str {
    match strip_chr_prefix(name) {
        "M" | "m" => "MT",
        plain => plain,
    }
}
