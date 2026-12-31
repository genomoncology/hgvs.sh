// Generated from schemas/*.json. Do not edit.
export const VCF_COLUMNS = {
  "allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "alt": { type: "string", description: "This alternate allele. Put one such as \"<DEL>\" in quotes." },
  "alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "assembly": { type: "string", description: "The reference assembly of the lookup." },
  "both_copies": { type: "boolean", description: "The child has two copies of this allele, one from each parent, and each parent has one. No on X, except on the ends that Y has too, and on Y and MT. Needs the child and both parents." },
  "caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "caller_somatic": { type: "boolean", description: "The caller passed this change as somatic in a tumor and normal pair. Reads Mutect2 or DRAGEN FILTER, Strelka2 SOMATIC, VarDict STATUS or VarScan2 SS. Filtered calls give no. Use caller_somatic = missing when the header or the row cannot tell." },
  "canonical": { type: "string", description: "Whether this is the default transcript of its gene." },
  "canonical_set": { type: "string", description: "Where the default transcripts come from, such as mane." },
  "catalog": { type: "string", description: "Where the transcript comes from, such as refseq." },
  "child.allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "child.alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "child.caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "child.depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "child.genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "child.gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "chosen_version": { type: "string", description: "The version of a default transcript that NCBI chose, if it is another one." },
  "chromosome": { type: "string", description: "The CHROM column. 17 and chr17 are the same, and so are M and MT." },
  "clinvar": { type: "string", description: "Looked up. The whole text of ClinVar's classification for inherited disease. ClinVar joins several terms with / or ; as in \"Pathogenic/Likely pathogenic\". Their order doesn't matter, and Likely_pathogenic works too. = and in compare the whole text. has finds one of its terms, alone or with others, and \"Pathogenic, low penetrance\" counts as Pathogenic too. A variant that ClinVar doesn't list is kept by not clinvar = \"Benign\" and found by clinvar = missing. So is one that ClinVar lists only together with others or as a haplotype, because it has no classification of its own. The summary counts those that a filter leaves out for that. The words for no value split missing into its reasons, as in clinvar = \"No record\". \"None found\" stands for that if the service can't tell whether ClinVar has the variant in another record, and then nobody can judge \"No record\". \"No classification\" is a record without an inherited one." },
  "clinvar.records.classifications": { type: "string", description: "Every ClinVar classification with its kind, as in germline:Benign&oncogenicity:Oncogenic. The column clinvar holds only the inherited one, without its kind, and clinvar_tumor the others." },
  "clinvar.records.classifications.review_status": { type: "string", description: "ClinVar's review status for each of those, in words." },
  "clinvar.records.classifications.statements": { type: "string", description: "What a tumor tier is about, with the number of submissions, and every other tier that a submission gives. It is empty if the service doesn't say." },
  "clinvar.status": { type: "string", description: "Says no_match when ClinVar has no record, and where ClinVar has the variant instead if it lists it only together with others or as a haplotype." },
  "clinvar_id": { type: "string", description: "Looked up. ClinVar's VariationID." },
  "clinvar_stars": { type: "string", description: "Looked up. ClinVar's review stars, 0 to 4, for the inherited classification." },
  "clinvar_tumor": { type: "string", description: "Looked up. The whole text of ClinVar's somatic clinical impact or oncogenicity classification, or with has one of its terms. The words for no value are those of clinvar, and \"No classification\" is a record without one for tumors." },
  "clinvar_tumor_stars": { type: "string", description: "Looked up. ClinVar's review stars, 0 to 4, for the somatic clinical impact and the oncogenicity classification. If a record has both, a filter and a sort use the higher number, so with clinvar_tumor = \"Oncogenic\" it may be the clinical impact one's. A table shows both, in the order of clinvar_tumor, as in 2&1." },
  "clinvar_tumor_use": { type: "string", description: "Looked up. What the tier in clinvar_tumor is about. A tier can have several uses, and this finds any of them. The kinds diagnosis, outlook and therapy find every use of their kind. Resistance to a drug has as high a tier as response to one, so name the use if it matters. A lower tier's uses aren't here. It is missing for a variant without a tier, and unknown if the service doesn't say." },
  "consequence": { type: "string", description: "Looked up. The main effect on a transcript. A filter also matches every reported effect by word, Sequence Ontology name or code, such as splice_region, splice_region_variant or SO:0001630. unknown finds variants whose lookup was refused, failed or skipped, distinct from missing where the service returned none. A variant can match consequence = missense (or missing) and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match rather than a variant the filter couldn't judge (alleles_unknown)." },
  "depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "error_code": { type: "string", description: "Why the lookup failed, as a code." },
  "error_message": { type: "string", description: "The same in words, or why there was no lookup." },
  "father.allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "father.alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "father.caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "father.depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "father.genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "father.gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "filter": { type: "string", description: "Any name in the FILTER column, such as PASS. Missing when it is a dot." },
  "gene": { type: "string", description: "Looked up. The gene symbol of a transcript. A filter also matches the current symbol when the service supplies it." },
  "genes_without_canonical": { type: "string", description: "The genes here that have no default transcript." },
  "genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "gnomad": { type: "string", description: "Looked up. What gnomAD's exomes say about the variant. seen: somebody has it. zero: gnomAD lists it, but no reading of it passed the checks. not_seen: gnomAD checked this spot well in many people and saw it in none. not_covered: gnomAD can't say, for example because it read hardly anyone here, so all of its numbers are missing. For zero and not_seen, every frequency and every number of people is 0, except gnomad_max_af on zero and gnomad_any_group_af on zero. Both need a large enough group to report 0." },
  "gnomad_af": { type: "number", description: "Looked up. The frequency among all alleles that gnomAD read, from 0 to 1. A variant can be common in one group and rare here." },
  "gnomad_any_group": { type: "string", description: "Looked up. The group with the frequency in gnomad_any_group_af. A tie favors a group that rare counts over Finnish (fin), Ashkenazi Jewish (asj) or remaining people (remaining). Missing for a zero or missing frequency." },
  "gnomad_any_group_af": { type: "number", description: "Looked up. The highest frequency, from 0 to 1, across all nine gnomAD groups with at least 2,000 alleles each, including the three that rare leaves out. Missing if none that large reports a frequency. Always 0 for not_seen." },
  "gnomad_hemi": { type: "integer", description: "Looked up. The people in gnomAD with one X or one Y who have the variant on it. Missing for a variant seen on another chromosome, or in the ends that X and Y share, so add or gnomad_hemi = missing to keep those." },
  "gnomad_hom": { type: "integer", description: "Looked up. The people in gnomAD who have the variant on both copies. People with one X or one Y aren't among them: see gnomad_hemi." },
  "gnomad_left_out_af": { type: "number", description: "Looked up. The highest frequency among the groups that gnomAD leaves out of its highest one: Finnish, Ashkenazi Jewish and remaining people." },
  "gnomad_max_af": { type: "number", description: "Looked up. The highest frequency, from 0 to 1, among gnomAD's groups with at least 2,000 alleles, or among the smaller ones if no group that large has a frequency. Then it is missing, not 0, if nobody in the smaller ones has the variant. It can differ from the highest group on gnomAD's site, which may be one of a few people. Finnish, Ashkenazi Jewish and remaining people don't count here, as at gnomAD: see gnomad_left_out_af." },
  "gnomad_max_an": { type: "integer", description: "Looked up. The alleles that gnomAD read in that group. Under 2,000, a high frequency can come from a few people. Missing if none of the groups has the variant." },
  "gnomad_max_group": { type: "string", description: "Looked up. The group with the frequency in gnomad_max_af: African and African American (afr), Admixed American (amr), East Asian (eas), Middle Eastern (mid), non-Finnish European (nfe) or South Asian (sas). Missing if none of them has the variant." },
  "gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "hgvs_c": { type: "string", description: "The name of the change on the transcript, c. or n." },
  "hgvs_g": { type: "string", description: "The genomic name of the change." },
  "hgvs_my_note": { type: "string", description: "A person's own note on this variant, from the INFO field HGVS_my_note." },
  "id": { type: "string", description: "Any name in the ID column. A row without one is kept by not id = rs1 and found by id = missing." },
  "input": { type: "string", description: "The variant as it was sent." },
  "label": { type: "string", description: "Why the transcript is preferred, such as mane_select." },
  "location.number": { type: "integer", description: "Which exon or intron it is." },
  "location.region": { type: "string", description: "Whether the change is in an exon or an intron." },
  "location.total": { type: "integer", description: "How many exons or introns the transcript has." },
  "mane_ensembl": { type: "string", description: "The matching Ensembl transcript in MANE." },
  "matched": { type: "string", description: "What the filter says about this line: yes, no or unknown. A line says no when the filter kept the variant for another of its transcripts. Only with --filter." },
  "mother.allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "mother.alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "mother.caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "mother.depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "mother.genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "mother.gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "name.error_code": { type: "string", description: "Why the change has no name on this transcript, as a code." },
  "name.error_message": { type: "string", description: "The same in words." },
  "names_available": { type: "integer", description: "How many transcripts the variant lies on, shown or not." },
  "new_in_child": { type: "boolean", description: "The child has this allele, on one copy or on two, and no parent who could pass it on does: neither of them, only the mother for a boy's X and for MT, only the father for Y. Needs the child and both parents. Unknown where a genotype that decides is missing. On autosomes, new_in_child and genotype = het asks for one copy only, as GATK and slivar do; it leaves out a boy's single copy on X or Y and a homoplasmic call on MT, which read as hom." },
  "normal.allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "normal.alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "normal.caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "normal.depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "normal.genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "normal.gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "pass": { type: "boolean", description: "FILTER is PASS. Missing when it is a dot, because no filter was run." },
  "position": { type: "integer", description: "The POS column, where the row starts. A range includes both ends." },
  "protein": { type: "string", description: "Looked up. The change in the protein. V600E, Val600Glu and \"p.(Val600Glu)\" are the same." },
  "protein.prediction": { type: "string", description: "Whether the change in the protein is known, unknown, absent or refused." },
  "quality": { type: "number", description: "The QUAL column." },
  "rare": { type: "boolean", description: "Looked up. Short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs." },
  "ref": { type: "string", description: "The REF column." },
  "releases": { type: "string", description: "The releases of the data that the answer comes from." },
  "row": { type: "integer", description: "The place of the row in the file, counting from 1." },
  "so_terms": { type: "string", description: "The consequence as Sequence Ontology codes." },
  "status": { type: "string", description: "What came of the lookup: ok, error or not_looked_up." },
  "strand": { type: "string", description: "The strand that the transcript is on, + or -." },
  "transcript": { type: "string", description: "Looked up. A transcript, with or without its version. A filter that names one looks at every transcript of the variant. Any other looks at those that --transcripts asks for: the canonical one of each gene unless you say otherwise, and all of them for a gene that has none." },
  "tumor.allele_fraction": { type: "number", description: "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO." },
  "tumor.alt_reads": { type: "integer", description: "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place." },
  "tumor.caller_fraction": { type: "number", description: "The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele." },
  "tumor.depth": { type: "number", description: "Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP." },
  "tumor.genotype": { type: "string", description: "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros." },
  "tumor.gq": { type: "number", description: "The sample's genotype quality (GQ)." },
  "warnings": { type: "string", description: "The service's warnings about this allele, once each. Empty after a lookup with no warnings." },
  "well_read": { type: "boolean", description: "The readings of the child and both parents are good, whatever else the filter asks. Only the mother isn't asked on Y, because she has none. Quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80% of the reads for one of two copies, and for a single X or Y more than 75%, or more than 30% if it is new in the child. At most one read in all of those called without the allele. Slivar differs in places, and docs/details.md says where and why." },
  "x_from_mother": { type: "boolean", description: "A boy has this allele on X, his mother has one copy and his father none. Needs the child and both parents, and the child's sex." },
} as const;

export type VcfColumn = keyof typeof VCF_COLUMNS;
export type VcfRecord = {
  readonly [K in VcfColumn]?: null | (
    typeof VCF_COLUMNS[K]["type"] extends "string" ? string :
    typeof VCF_COLUMNS[K]["type"] extends "boolean" ? boolean : number
  );
} & { readonly [K in `${VcfColumn}_state`]?: string | null } & { readonly partners?: Partner[] };

/** One row of a VCF, including every alternate allele in its original order. */
export type VcfRow = {
  /** Each alternate allele and its outcome. */
  readonly alts: Array<AltEntry>;
  /** Chromosome. */
  readonly chrom: string;
  /** Original ID. */
  readonly id: string;
  /** Alternate alleles that met the filter, if one was supplied. */
  readonly matched?: Array<string> | null;
  /** Position on the chromosome. */
  readonly pos: number;
  /** Reference bases. */
  readonly ref: string;
  /** Data row, starting at one. */
  readonly row: number;
};

/** One alternate allele of a streamed VCF row. */
export type AltEntry = {
  /** Original ALT. */
  readonly alt: string;
  /** Other changes on the opposite copy, only with the two_hits filter. */
  readonly partners?: Array<Partner> | null;
  /** Service warnings in JSON Lines. Empty after a quiet lookup, omitted without an answer. */
  readonly warnings?: string | null;
  /** The answer. */
  readonly result: Record<string, unknown>;
  readonly status: "ok";
} | {
  /** Original ALT. */
  readonly alt: string;
  /** Other changes on the opposite copy, only with the two_hits filter. */
  readonly partners?: Array<Partner> | null;
  /** Service warnings in JSON Lines. Empty after a quiet lookup, omitted without an answer. */
  readonly warnings?: string | null;
  /** Why. */
  readonly error: Record<string, unknown>;
  /** Fields that this version doesn't know. They stood beside the error, and not beside what the output says itself. */
  readonly more?: Record<string, unknown>;
  readonly status: "error";
} | {
  /** Original ALT. */
  readonly alt: string;
  /** Other changes on the opposite copy, only with the two_hits filter. */
  readonly partners?: Array<Partner> | null;
  /** Service warnings in JSON Lines. Empty after a quiet lookup, omitted without an answer. */
  readonly warnings?: string | null;
  /** Why. */
  readonly reason: string;
  readonly status: "not_looked_up";
};

/** Another change in this gene on the child's other copy. */
export type Partner = {
  /** The partner's chromosome, position, REF and ALT, separated by vertical bars. */
  readonly change: string;
  /** A shared gene when either change overlaps more than one gene. */
  readonly gene?: string | null;
  /** One-based variant row, including rows excluded by the filter. */
  readonly row: number;
};

/** The answer. */
export type Choices = {
  /** Failed lookups of this field. */
  readonly failed?: number;
  readonly missing?: number | null;
  readonly more: number;
  /** Why no counts are available for this question. */
  readonly omitted?: string | null;
  readonly range?: Range | null;
  readonly scope: string;
  readonly unavailable?: number | null;
  readonly values: Array<Choice>;
};

export type Choice = {
  readonly count?: number | null;
  /** Those that `has` finds in it, for a field that combines terms. */
  readonly terms?: Array<string> | null;
  readonly value: string;
};

export type Range = {
  readonly from: number;
  readonly to: number;
};

/** Final or partial counts for circles or chart bars. */
export type DiagramData = {
  /** Failed lookups needed for these counts. */
  readonly failed?: number;
  readonly none: Slice;
  readonly parts: Array<Slice>;
  readonly passedTumorOnly?: Slice | null;
  readonly questions?: Array<QuestionCounts> | null;
  /** Why two_hits was left out of the family questions. */
  readonly twoHitsOmitted?: string | null;
  readonly unsettled: Slice;
  readonly whole: Slice;
} | {
  readonly bars: Array<Slice>;
  /** Failed lookups needed for these counts. */
  readonly failed?: number;
  readonly notCounted: Slice;
  readonly sample?: string | null;
  readonly total: Slice;
  readonly unknown?: Slice | null;
};

/** Counts for one family question (`new_in_child`, `both_copies`, `x_from_mother` or `two_hits`) by part. With `two_hits`, all question filters are empty because adding a condition retests both partners. */
export type QuestionCounts = {
  readonly byPart: Record<string, number>;
  readonly count: number;
  readonly filter: string;
  readonly id: string;
  readonly notWellRead: number;
  readonly notWellReadFilter: string;
  readonly unknown: number;
  readonly unknownByPart: Record<string, number>;
  readonly unknownFilter: string;
  readonly wellRead: number;
  readonly wellReadByPart: Record<string, number>;
  readonly wellReadFilter: string;
  readonly withoutAReading: number;
  readonly withoutAReadingFilter: string;
};

/** One circle part, chart bar, or unnamed bucket. With `two_hits`, only `whole` and `total` keep their filter because adding a condition retests both partners. */
export type Slice = {
  readonly count: number;
  readonly filter: string;
  readonly id?: string | null;
};

/** An owned snapshot of a note or a pending removal. */
export type Note = {
  readonly alt: string;
  readonly chromosome: string;
  readonly note: string;
  readonly position: number;
  readonly ref: string;
  readonly row: number;
  readonly saved: boolean;
};

/** How many variants have a note, and how many differ from the last confirmed text. */
export type Counts = {
  readonly unsaved: number;
  readonly variants: number;
};

/** The last question's progress. Counts are of alleles, including each ALT separately. */
export type VcfProgress = {
  /** Bytes read during the scan. */
  readonly bytes_read: number;
  /** Size of the file. */
  readonly bytes_total: number;
  /** Whether the count is final. */
  readonly done: boolean;
  /** Failed lookups. */
  readonly failed: number;
  /** Why the session is waiting for a service and when it will retry. */
  readonly held: Held | null;
  /** Lookups that finished. */
  readonly looked_up: number;
  /** Matching alleles. */
  readonly results: number;
  /** Lookups still needed. */
  readonly to_look_up: number;
  /** Undecided alleles. */
  readonly unknown: number;
  /** Alleles read. */
  readonly variants: number;
};

/** What a page is told about lookups that got no answer. */
export type Held = {
  /** None while they are being tried again. */
  readonly again?: number | null;
  readonly message: string;
  readonly variants: number;
};

/** The lines that can't be read. */
export type Unreadables = {
  readonly count: number;
  readonly first: Array<Unreadable>;
};

/** A line that can't be read. */
export type Unreadable = {
  /** Its place in the text of the file, counting from 1. */
  readonly line: number;
  readonly reason: string;
};

/** Everything that is known before the first request. */
export type Plan = {
  /** Why nothing can be looked up. */
  readonly fault?: Fault | null;
  /** Rows with a variant that the file hides. They are looked up too. */
  readonly hiddenRows: number;
  /** Why our columns have no room in the sheet. The table can still be saved as text. */
  readonly noRoom?: Fault | null;
  readonly sheets: Array<OneSheet>;
  readonly tables: Array<OneTable>;
  readonly toSend: Sent;
};

/** What would be sent. */
export type Sent = {
  readonly changes: number;
  readonly genes: number;
  readonly later: Later;
  /** Pending input texts, once per genome build. Later questions depend on service replies. */
  readonly names?: Array<string>;
  /** Different rs numbers, alone or beside a change. */
  readonly numbers: number;
  readonly places: number;
  /** Texts with a star name such as `CYP2C9*3`. */
  readonly starNames: number;
  readonly texts: number;
  readonly transcripts: number;
};

/** What can follow. */
export type Later = {
  /** The most texts that can follow. */
  readonly atMost: number;
  readonly frequencies: number;
  readonly otherBuild: number;
};

/** What would be read from one table. */
export type OneTable = {
  readonly assembly: string;
  readonly columns: Array<UsedColumn>;
  /** Its first and its last row in the file, with what stands above its headings. */
  readonly from: number;
  readonly headerRow: number;
  /** Those of them that hold variants too. */
  readonly leftOut: Array<LeftOutColumn>;
  readonly message?: string | null;
  /** What a person has to choose before anything of it can be looked up, and why. */
  readonly missing?: string | null;
  /** Columns that nothing is sent from. */
  readonly notSent: Array<Column>;
  /** The first rows below the headings. */
  readonly rows: Array<Array<string>>;
  readonly to: number;
};

/** A column by its heading, and as a person finds it. */
export type Column = {
  /** Its letters in Excel, and its number in a text. */
  readonly column: string;
  readonly heading: string;
  readonly number: number;
};

/** A column with variants that isn't looked up. */
export type LeftOutColumn = {
  /** Its letters in Excel, and its number in a text. */
  readonly column: string;
  readonly heading: string;
  readonly holds: Holds;
  readonly number: number;
};

/** What such a column holds. */
export type Holds = "not_compared" | "dna" | "protein" | "place";

/** A column by its heading, and as a person finds it. */
export type UsedColumn = {
  /** Its letters in Excel, and its number in a text. */
  readonly column: string;
  readonly heading: string;
  /** Whether something of it is sent. The table's own classification is only compared, and what is `checked` is only checked. */
  readonly isSent: boolean;
  readonly number: number;
  readonly use: Use;
};

/** What a column is for. */
export type Use = "gene" | "transcript" | "dna" | "protein" | "class" | "rs" | "star" | "place" | "build" | "checked";

/** A sheet of an Excel file. */
export type OneSheet = {
  /** How many of its cells hold a DNA change or place, or protein changes, star names or rs numbers if it has none. A hidden sheet is read only if somebody takes it. */
  readonly changes?: number | null;
  readonly isHidden: boolean;
  /** Whether it is the one that is read. */
  readonly isTaken: boolean;
  readonly name: string;
};

/** Why something can't be done. */
export type Fault = {
  readonly code: string;
  readonly message: string;
  /** What a person has to choose. */
  readonly missing?: string | null;
};

/** What a finished file is. */
export type Saved = {
  /** How its name ends. A text keeps the ending that it had. */
  readonly ending?: string | null;
  /** How many bytes it has. */
  readonly length: number;
  /** Rows about which not everything was asked. The file says so. */
  readonly open: number;
  readonly rowsIn: number;
  readonly rowsOut: number;
  /** The numbers in one line. */
  readonly summary: string;
};

/** The numbers for all rows. */
export type Summary = {
  readonly check: number;
  /** Rows that ClinVar puts into another group. */
  readonly differ: number;
  /** Changes that the service failed on. */
  readonly failed: number;
  readonly noVariant: number;
  readonly notRead: number;
  readonly ok: number;
  /** Rows about which not everything was asked. */
  readonly open: number;
  readonly remarks: Array<OneRemark>;
  readonly rows: number;
};

/** A sentence about a whole table. */
export type OneRemark = {
  readonly isWarning: boolean;
  /** The choice that helps, and its value. */
  readonly settledBy?: string | null;
  readonly table: number;
  readonly text: string;
  readonly value?: string | null;
};

/** A row with its answer. */
export type OneRow = {
  /** The text that a person wrote for it. */
  readonly corrected?: string | null;
  /** Whether something about it wasn't asked yet. */
  readonly isOpen: boolean;
  /** The texts that were read from it, as they are sent. */
  readonly names: Array<string>;
  readonly note: string;
  readonly notes: Array<OneNote>;
  /** Our answer fields use their standard keys. If a heading already exists in the input, the saved file adds a suffix such as _2 to our headings. These keys stay the same. */
  readonly ours: Record<string, string>;
  /** The person's own cells. */
  readonly own: Array<string>;
  /** Its number in the file, counted from 1. */
  readonly row: number;
  readonly status: string;
  readonly table: number;
};

export type OneNote = {
  readonly isDoubt: boolean;
  readonly reason: string;
  readonly text: string;
};

/** The rows with one reason to doubt. */
export type OneReason = {
  readonly count: number;
  readonly examples: Array<Example>;
  readonly reason: string;
  /** The choice for a whole table that can settle it. */
  readonly settledBy?: string | null;
  /** How many of them each table has. */
  readonly tables: Array<InTable>;
};

export type InTable = {
  readonly count: number;
  readonly table: number;
};

export type Example = {
  readonly names: Array<string>;
  readonly row: number;
  readonly text: string;
};

/** A row that ClinVar puts into another group than the table does. */
export type Difference = {
  readonly clinvar: string;
  readonly names: Array<string>;
  /** The table's word. */
  readonly own: string;
  readonly row: number;
  readonly stars: string;
  readonly table: number;
};
