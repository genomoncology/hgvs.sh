# Generated from schemas/*.json. Do not edit.
"""VCF column names, nullable types and meanings from the file reader."""
from __future__ import annotations

from typing import Any, TypedDict

VCF_COLUMNS: dict[str, tuple[type[Any], str]] = {
    'allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'alt': (str, 'This alternate allele. Put one such as "<DEL>" in quotes.'),
    'alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'assembly': (str, 'The reference assembly of the lookup.'),
    'both_copies': (bool, 'The child has two copies of this allele, one from each parent, and each parent has one. No on X, except on the ends that Y has too, and on Y and MT. Needs the child and both parents.'),
    'caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'caller_somatic': (bool, 'The caller passed this change as somatic in a tumor and normal pair. Reads Mutect2 or DRAGEN FILTER, Strelka2 SOMATIC, VarDict STATUS or VarScan2 SS. Filtered calls give no. Use caller_somatic = missing when the header or the row cannot tell.'),
    'canonical': (str, 'Whether this is the default transcript of its gene.'),
    'canonical_set': (str, 'Where the default transcripts come from, such as mane.'),
    'catalog': (str, 'Where the transcript comes from, such as refseq.'),
    'child.allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'child.alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'child.caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'child.depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'child.genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'child.gq': (float, "The sample's genotype quality (GQ)."),
    'chosen_version': (str, 'The version of a default transcript that NCBI chose, if it is another one.'),
    'chromosome': (str, 'The CHROM column. 17 and chr17 are the same, and so are M and MT.'),
    'clinvar': (str, 'Looked up. The whole text of ClinVar\'s classification for inherited disease. ClinVar joins several terms with / or ; as in "Pathogenic/Likely pathogenic". Their order doesn\'t matter, and Likely_pathogenic works too. = and in compare the whole text. has finds one of its terms, alone or with others, and "Pathogenic, low penetrance" counts as Pathogenic too. A variant that ClinVar doesn\'t list is kept by not clinvar = "Benign" and found by clinvar = missing. So is one that ClinVar lists only together with others or as a haplotype, because it has no classification of its own. The summary counts those that a filter leaves out for that. The words for no value split missing into its reasons, as in clinvar = "No record". "None found" stands for that if the service can\'t tell whether ClinVar has the variant in another record, and then nobody can judge "No record". "No classification" is a record without an inherited one.'),
    'clinvar.records.classifications': (str, 'Every ClinVar classification with its kind, as in germline:Benign&oncogenicity:Oncogenic. The column clinvar holds only the inherited one, without its kind, and clinvar_tumor the others.'),
    'clinvar.records.classifications.review_status': (str, "ClinVar's review status for each of those, in words."),
    'clinvar.records.classifications.statements': (str, "What a tumor tier is about, with the number of submissions, and every other tier that a submission gives. It is empty if the service doesn't say."),
    'clinvar.status': (str, 'Says no_match when ClinVar has no record, and where ClinVar has the variant instead if it lists it only together with others or as a haplotype.'),
    'clinvar_id': (str, "Looked up. ClinVar's VariationID."),
    'clinvar_stars': (str, "Looked up. ClinVar's review stars, 0 to 4, for the inherited classification."),
    'clinvar_tumor': (str, 'Looked up. The whole text of ClinVar\'s somatic clinical impact or oncogenicity classification, or with has one of its terms. The words for no value are those of clinvar, and "No classification" is a record without one for tumors.'),
    'clinvar_tumor_stars': (str, 'Looked up. ClinVar\'s review stars, 0 to 4, for the somatic clinical impact and the oncogenicity classification. If a record has both, a filter and a sort use the higher number, so with clinvar_tumor = "Oncogenic" it may be the clinical impact one\'s. A table shows both, in the order of clinvar_tumor, as in 2&1.'),
    'clinvar_tumor_use': (str, "Looked up. What the tier in clinvar_tumor is about. A tier can have several uses, and this finds any of them. The kinds diagnosis, outlook and therapy find every use of their kind. Resistance to a drug has as high a tier as response to one, so name the use if it matters. A lower tier's uses aren't here. It is missing for a variant without a tier, and unknown if the service doesn't say."),
    'consequence': (str, "Looked up. The main effect on a transcript. A filter also matches every reported effect by word, Sequence Ontology name or code, such as splice_region, splice_region_variant or SO:0001630. unknown finds variants whose lookup was refused, failed or skipped, distinct from missing where the service returned none. A variant can match consequence = missense (or missing) and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match rather than a variant the filter couldn't judge (alleles_unknown)."),
    'depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'error_code': (str, 'Why the lookup failed, as a code.'),
    'error_message': (str, 'The same in words, or why there was no lookup.'),
    'father.allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'father.alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'father.caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'father.depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'father.genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'father.gq': (float, "The sample's genotype quality (GQ)."),
    'filter': (str, 'Any name in the FILTER column, such as PASS. Missing when it is a dot.'),
    'gene': (str, 'Looked up. The gene symbol of a transcript. A filter also matches the current symbol when the service supplies it.'),
    'genes_without_canonical': (str, 'The genes here that have no default transcript.'),
    'genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'gnomad': (str, "Looked up. What gnomAD's exomes say about the variant. seen: somebody has it. zero: gnomAD lists it, but no reading of it passed the checks. not_seen: gnomAD checked this spot well in many people and saw it in none. not_covered: gnomAD can't say, for example because it read hardly anyone here, so all of its numbers are missing. For zero and not_seen, every frequency and every number of people is 0, except gnomad_max_af on zero and gnomad_any_group_af on zero. Both need a large enough group to report 0."),
    'gnomad_af': (float, 'Looked up. The frequency among all alleles that gnomAD read, from 0 to 1. A variant can be common in one group and rare here.'),
    'gnomad_any_group': (str, 'Looked up. The group with the frequency in gnomad_any_group_af. A tie favors a group that rare counts over Finnish (fin), Ashkenazi Jewish (asj) or remaining people (remaining). Missing for a zero or missing frequency.'),
    'gnomad_any_group_af': (float, 'Looked up. The highest frequency, from 0 to 1, across all nine gnomAD groups with at least 2,000 alleles each, including the three that rare leaves out. Missing if none that large reports a frequency. Always 0 for not_seen.'),
    'gnomad_hemi': (int, 'Looked up. The people in gnomAD with one X or one Y who have the variant on it. Missing for a variant seen on another chromosome, or in the ends that X and Y share, so add or gnomad_hemi = missing to keep those.'),
    'gnomad_hom': (int, "Looked up. The people in gnomAD who have the variant on both copies. People with one X or one Y aren't among them: see gnomad_hemi."),
    'gnomad_left_out_af': (float, 'Looked up. The highest frequency among the groups that gnomAD leaves out of its highest one: Finnish, Ashkenazi Jewish and remaining people.'),
    'gnomad_max_af': (float, "Looked up. The highest frequency, from 0 to 1, among gnomAD's groups with at least 2,000 alleles, or among the smaller ones if no group that large has a frequency. Then it is missing, not 0, if nobody in the smaller ones has the variant. It can differ from the highest group on gnomAD's site, which may be one of a few people. Finnish, Ashkenazi Jewish and remaining people don't count here, as at gnomAD: see gnomad_left_out_af."),
    'gnomad_max_an': (int, 'Looked up. The alleles that gnomAD read in that group. Under 2,000, a high frequency can come from a few people. Missing if none of the groups has the variant.'),
    'gnomad_max_group': (str, 'Looked up. The group with the frequency in gnomad_max_af: African and African American (afr), Admixed American (amr), East Asian (eas), Middle Eastern (mid), non-Finnish European (nfe) or South Asian (sas). Missing if none of them has the variant.'),
    'gq': (float, "The sample's genotype quality (GQ)."),
    'hgvs_c': (str, 'The name of the change on the transcript, c. or n.'),
    'hgvs_g': (str, 'The genomic name of the change.'),
    'hgvs_my_note': (str, "A person's own note on this variant, from the INFO field HGVS_my_note."),
    'id': (str, 'Any name in the ID column. A row without one is kept by not id = rs1 and found by id = missing.'),
    'input': (str, 'The variant as it was sent.'),
    'label': (str, 'Why the transcript is preferred, such as mane_select.'),
    'location.number': (int, 'Which exon or intron it is.'),
    'location.region': (str, 'Whether the change is in an exon or an intron.'),
    'location.total': (int, 'How many exons or introns the transcript has.'),
    'mane_ensembl': (str, 'The matching Ensembl transcript in MANE.'),
    'matched': (str, 'What the filter says about this line: yes, no or unknown. A line says no when the filter kept the variant for another of its transcripts. Only with --filter.'),
    'mother.allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'mother.alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'mother.caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'mother.depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'mother.genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'mother.gq': (float, "The sample's genotype quality (GQ)."),
    'name.error_code': (str, 'Why the change has no name on this transcript, as a code.'),
    'name.error_message': (str, 'The same in words.'),
    'names_available': (int, 'How many transcripts the variant lies on, shown or not.'),
    'new_in_child': (bool, "The child has this allele, on one copy or on two, and no parent who could pass it on does: neither of them, only the mother for a boy's X and for MT, only the father for Y. Needs the child and both parents. Unknown where a genotype that decides is missing. On autosomes, new_in_child and genotype = het asks for one copy only, as GATK and slivar do; it leaves out a boy's single copy on X or Y and a homoplasmic call on MT, which read as hom."),
    'normal.allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'normal.alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'normal.caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'normal.depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'normal.genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'normal.gq': (float, "The sample's genotype quality (GQ)."),
    'pass': (bool, 'FILTER is PASS. Missing when it is a dot, because no filter was run.'),
    'position': (int, 'The POS column, where the row starts. A range includes both ends.'),
    'protein': (str, 'Looked up. The change in the protein. V600E, Val600Glu and "p.(Val600Glu)" are the same.'),
    'protein.prediction': (str, 'Whether the change in the protein is known, unknown, absent or refused.'),
    'quality': (float, 'The QUAL column.'),
    'rare': (bool, "Looked up. Short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs."),
    'ref': (str, 'The REF column.'),
    'releases': (str, 'The releases of the data that the answer comes from.'),
    'row': (int, 'The place of the row in the file, counting from 1.'),
    'so_terms': (str, 'The consequence as Sequence Ontology codes.'),
    'status': (str, 'What came of the lookup: ok, error or not_looked_up.'),
    'strand': (str, 'The strand that the transcript is on, + or -.'),
    'transcript': (str, 'Looked up. A transcript, with or without its version. A filter that names one looks at every transcript of the variant. Any other looks at those that --transcripts asks for: the canonical one of each gene unless you say otherwise, and all of them for a gene that has none.'),
    'tumor.allele_fraction': (float, "Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO."),
    'tumor.alt_reads': (int, "How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place."),
    'tumor.caller_fraction': (float, 'The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.'),
    'tumor.depth': (float, 'Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.'),
    'tumor.genotype': (str, "The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros."),
    'tumor.gq': (float, "The sample's genotype quality (GQ)."),
    'warnings': (str, "The service's warnings about this allele, once each. Empty after a lookup with no warnings."),
    'well_read': (bool, "The readings of the child and both parents are good, whatever else the filter asks. Only the mother isn't asked on Y, because she has none. Quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80% of the reads for one of two copies, and for a single X or Y more than 75%, or more than 30% if it is new in the child. At most one read in all of those called without the allele. Slivar differs in places, and docs/details.md says where and why."),
    'x_from_mother': (bool, "A boy has this allele on X, his mother has one copy and his father none. Needs the child and both parents, and the child's sex."),
}

class _PartnerPlace(TypedDict):
    row: int
    change: str


class VcfPartner(_PartnerPlace, total=False):
    gene: str


VcfRecord = TypedDict("VcfRecord", {
    'partners': list[VcfPartner],
    'allele_fraction': float | None,
    'allele_fraction_state': str | None,
    'alt': str | None,
    'alt_state': str | None,
    'alt_reads': int | None,
    'alt_reads_state': str | None,
    'assembly': str | None,
    'assembly_state': str | None,
    'both_copies': bool | None,
    'both_copies_state': str | None,
    'caller_fraction': float | None,
    'caller_fraction_state': str | None,
    'caller_somatic': bool | None,
    'caller_somatic_state': str | None,
    'canonical': str | None,
    'canonical_state': str | None,
    'canonical_set': str | None,
    'canonical_set_state': str | None,
    'catalog': str | None,
    'catalog_state': str | None,
    'child.allele_fraction': float | None,
    'child.allele_fraction_state': str | None,
    'child.alt_reads': int | None,
    'child.alt_reads_state': str | None,
    'child.caller_fraction': float | None,
    'child.caller_fraction_state': str | None,
    'child.depth': float | None,
    'child.depth_state': str | None,
    'child.genotype': str | None,
    'child.genotype_state': str | None,
    'child.gq': float | None,
    'child.gq_state': str | None,
    'chosen_version': str | None,
    'chosen_version_state': str | None,
    'chromosome': str | None,
    'chromosome_state': str | None,
    'clinvar': str | None,
    'clinvar_state': str | None,
    'clinvar.records.classifications': str | None,
    'clinvar.records.classifications_state': str | None,
    'clinvar.records.classifications.review_status': str | None,
    'clinvar.records.classifications.review_status_state': str | None,
    'clinvar.records.classifications.statements': str | None,
    'clinvar.records.classifications.statements_state': str | None,
    'clinvar.status': str | None,
    'clinvar.status_state': str | None,
    'clinvar_id': str | None,
    'clinvar_id_state': str | None,
    'clinvar_stars': str | None,
    'clinvar_stars_state': str | None,
    'clinvar_tumor': str | None,
    'clinvar_tumor_state': str | None,
    'clinvar_tumor_stars': str | None,
    'clinvar_tumor_stars_state': str | None,
    'clinvar_tumor_use': str | None,
    'clinvar_tumor_use_state': str | None,
    'consequence': str | None,
    'consequence_state': str | None,
    'depth': float | None,
    'depth_state': str | None,
    'error_code': str | None,
    'error_code_state': str | None,
    'error_message': str | None,
    'error_message_state': str | None,
    'father.allele_fraction': float | None,
    'father.allele_fraction_state': str | None,
    'father.alt_reads': int | None,
    'father.alt_reads_state': str | None,
    'father.caller_fraction': float | None,
    'father.caller_fraction_state': str | None,
    'father.depth': float | None,
    'father.depth_state': str | None,
    'father.genotype': str | None,
    'father.genotype_state': str | None,
    'father.gq': float | None,
    'father.gq_state': str | None,
    'filter': str | None,
    'filter_state': str | None,
    'gene': str | None,
    'gene_state': str | None,
    'genes_without_canonical': str | None,
    'genes_without_canonical_state': str | None,
    'genotype': str | None,
    'genotype_state': str | None,
    'gnomad': str | None,
    'gnomad_state': str | None,
    'gnomad_af': float | None,
    'gnomad_af_state': str | None,
    'gnomad_any_group': str | None,
    'gnomad_any_group_state': str | None,
    'gnomad_any_group_af': float | None,
    'gnomad_any_group_af_state': str | None,
    'gnomad_hemi': int | None,
    'gnomad_hemi_state': str | None,
    'gnomad_hom': int | None,
    'gnomad_hom_state': str | None,
    'gnomad_left_out_af': float | None,
    'gnomad_left_out_af_state': str | None,
    'gnomad_max_af': float | None,
    'gnomad_max_af_state': str | None,
    'gnomad_max_an': int | None,
    'gnomad_max_an_state': str | None,
    'gnomad_max_group': str | None,
    'gnomad_max_group_state': str | None,
    'gq': float | None,
    'gq_state': str | None,
    'hgvs_c': str | None,
    'hgvs_c_state': str | None,
    'hgvs_g': str | None,
    'hgvs_g_state': str | None,
    'hgvs_my_note': str | None,
    'hgvs_my_note_state': str | None,
    'id': str | None,
    'id_state': str | None,
    'input': str | None,
    'input_state': str | None,
    'label': str | None,
    'label_state': str | None,
    'location.number': int | None,
    'location.number_state': str | None,
    'location.region': str | None,
    'location.region_state': str | None,
    'location.total': int | None,
    'location.total_state': str | None,
    'mane_ensembl': str | None,
    'mane_ensembl_state': str | None,
    'matched': str | None,
    'matched_state': str | None,
    'mother.allele_fraction': float | None,
    'mother.allele_fraction_state': str | None,
    'mother.alt_reads': int | None,
    'mother.alt_reads_state': str | None,
    'mother.caller_fraction': float | None,
    'mother.caller_fraction_state': str | None,
    'mother.depth': float | None,
    'mother.depth_state': str | None,
    'mother.genotype': str | None,
    'mother.genotype_state': str | None,
    'mother.gq': float | None,
    'mother.gq_state': str | None,
    'name.error_code': str | None,
    'name.error_code_state': str | None,
    'name.error_message': str | None,
    'name.error_message_state': str | None,
    'names_available': int | None,
    'names_available_state': str | None,
    'new_in_child': bool | None,
    'new_in_child_state': str | None,
    'normal.allele_fraction': float | None,
    'normal.allele_fraction_state': str | None,
    'normal.alt_reads': int | None,
    'normal.alt_reads_state': str | None,
    'normal.caller_fraction': float | None,
    'normal.caller_fraction_state': str | None,
    'normal.depth': float | None,
    'normal.depth_state': str | None,
    'normal.genotype': str | None,
    'normal.genotype_state': str | None,
    'normal.gq': float | None,
    'normal.gq_state': str | None,
    'pass': bool | None,
    'pass_state': str | None,
    'position': int | None,
    'position_state': str | None,
    'protein': str | None,
    'protein_state': str | None,
    'protein.prediction': str | None,
    'protein.prediction_state': str | None,
    'quality': float | None,
    'quality_state': str | None,
    'rare': bool | None,
    'rare_state': str | None,
    'ref': str | None,
    'ref_state': str | None,
    'releases': str | None,
    'releases_state': str | None,
    'row': int | None,
    'row_state': str | None,
    'so_terms': str | None,
    'so_terms_state': str | None,
    'status': str | None,
    'status_state': str | None,
    'strand': str | None,
    'strand_state': str | None,
    'transcript': str | None,
    'transcript_state': str | None,
    'tumor.allele_fraction': float | None,
    'tumor.allele_fraction_state': str | None,
    'tumor.alt_reads': int | None,
    'tumor.alt_reads_state': str | None,
    'tumor.caller_fraction': float | None,
    'tumor.caller_fraction_state': str | None,
    'tumor.depth': float | None,
    'tumor.depth_state': str | None,
    'tumor.genotype': str | None,
    'tumor.genotype_state': str | None,
    'tumor.gq': float | None,
    'tumor.gq_state': str | None,
    'warnings': str | None,
    'warnings_state': str | None,
    'well_read': bool | None,
    'well_read_state': str | None,
    'x_from_mother': bool | None,
    'x_from_mother_state': str | None,
}, total=False)


class VcfRow:
    'One row of a VCF, including every alternate allele in its original order.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Each alternate allele and its outcome.
        self.alts: list[AltEntry] = [AltEntry(x) for x in data['alts']]
        # Chromosome.
        self.chrom: str = data['chrom']
        # Original ID.
        self.id: str = data['id']
        # Alternate alleles that met the filter, if one was supplied.
        self.matched: list[str] | None = data['matched'] if data.get('matched') is not None else None
        # Position on the chromosome.
        self.pos: int = data['pos']
        # Reference bases.
        self.ref: str = data['ref']
        # Data row, starting at one.
        self.row: int = data['row']


class AltEntry:
    'One alternate allele of a streamed VCF row.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Original ALT.
        self.alt: str = data['alt']
        # Other changes on the opposite copy, only with the two_hits filter.
        self.partners: list[Partner] | None = [Partner(x) for x in data['partners']] if data.get('partners') is not None else None
        # Service warnings in JSON Lines. Empty after a quiet lookup, omitted without an answer.
        self.warnings: str | None = data['warnings'] if data.get('warnings') is not None else None
        # The answer.
        self.result: dict[str, Any] | None = data['result'] if data.get('result') is not None else None
        self.status: str | None = data['status'] if data.get('status') is not None else None
        # Why.
        self.error: dict[str, Any] | None = data['error'] if data.get('error') is not None else None
        # Fields that this version doesn't know. They stood beside the error, and not beside what the output says itself.
        self.more: dict[str, Any] | None = data['more'] if data.get('more') is not None else None
        # Why.
        self.reason: str | None = data['reason'] if data.get('reason') is not None else None


class Partner:
    "Another change in this gene on the child's other copy."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # The partner's chromosome, position, REF and ALT, separated by vertical bars.
        self.change: str = data['change']
        # A shared gene when either change overlaps more than one gene.
        self.gene: str | None = data['gene'] if data.get('gene') is not None else None
        # One-based variant row, including rows excluded by the filter.
        self.row: int = data['row']


class Choices:
    'The answer.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Failed lookups of this field.
        self.failed: int | None = data['failed'] if data.get('failed') is not None else None
        self.missing: int | None = data['missing'] if data.get('missing') is not None else None
        self.more: int = data['more']
        # Why no counts are available for this question.
        self.omitted: str | None = data['omitted'] if data.get('omitted') is not None else None
        self.range: Range | None = Range(data['range']) if data.get('range') is not None else None
        self.scope: str = data['scope']
        self.unavailable: int | None = data['unavailable'] if data.get('unavailable') is not None else None
        self.values: list[Choice] = [Choice(x) for x in data['values']]


class Choice:
    'Choice'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.count: int | None = data['count'] if data.get('count') is not None else None
        # Those that `has` finds in it, for a field that combines terms.
        self.terms: list[str] | None = data['terms'] if data.get('terms') is not None else None
        self.value: str = data['value']


class Range:
    'Range'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.from_: float = data['from']
        self.to: float = data['to']


class DiagramData:
    'Final or partial counts for circles or chart bars.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Failed lookups needed for these counts.
        self.failed: int | None = data['failed'] if data.get('failed') is not None else None
        self.none: Slice | None = Slice(data['none']) if data.get('none') is not None else None
        self.parts: list[Slice] | None = [Slice(x) for x in data['parts']] if data.get('parts') is not None else None
        self.passed_tumor_only: Slice | None = Slice(data['passedTumorOnly']) if data.get('passedTumorOnly') is not None else None
        self.questions: list[QuestionCounts] | None = [QuestionCounts(x) for x in data['questions']] if data.get('questions') is not None else None
        # Why two_hits was left out of the family questions.
        self.two_hits_omitted: str | None = data['twoHitsOmitted'] if data.get('twoHitsOmitted') is not None else None
        self.unsettled: Slice | None = Slice(data['unsettled']) if data.get('unsettled') is not None else None
        self.whole: Slice | None = Slice(data['whole']) if data.get('whole') is not None else None
        self.bars: list[Slice] | None = [Slice(x) for x in data['bars']] if data.get('bars') is not None else None
        self.not_counted: Slice | None = Slice(data['notCounted']) if data.get('notCounted') is not None else None
        self.sample: str | None = data['sample'] if data.get('sample') is not None else None
        self.total: Slice | None = Slice(data['total']) if data.get('total') is not None else None
        self.unknown: Slice | None = Slice(data['unknown']) if data.get('unknown') is not None else None


class QuestionCounts:
    'Counts for one family question (`new_in_child`, `both_copies`, `x_from_mother` or `two_hits`) by part.\nWith `two_hits`, all question filters are empty because adding a condition retests both partners.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.by_part: dict[str, Any] = data['byPart']
        self.count: int = data['count']
        self.filter: str = data['filter']
        self.id: str = data['id']
        self.not_well_read: int = data['notWellRead']
        self.not_well_read_filter: str = data['notWellReadFilter']
        self.unknown: int = data['unknown']
        self.unknown_by_part: dict[str, Any] = data['unknownByPart']
        self.unknown_filter: str = data['unknownFilter']
        self.well_read: int = data['wellRead']
        self.well_read_by_part: dict[str, Any] = data['wellReadByPart']
        self.well_read_filter: str = data['wellReadFilter']
        self.without_a_reading: int = data['withoutAReading']
        self.without_a_reading_filter: str = data['withoutAReadingFilter']


class Slice:
    'One circle part, chart bar, or unnamed bucket.\nWith `two_hits`, only `whole` and `total` keep their filter because adding a condition retests both partners.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.count: int = data['count']
        self.filter: str = data['filter']
        self.id: str | None = data['id'] if data.get('id') is not None else None


class Note:
    'An owned snapshot of a note or a pending removal.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.alt: str = data['alt']
        self.chromosome: str = data['chromosome']
        self.note: str = data['note']
        self.position: int = data['position']
        self.ref: str = data['ref']
        self.row: int = data['row']
        self.saved: bool = data['saved']


class Counts:
    'How many variants have a note, and how many differ from the last confirmed text.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.unsaved: int = data['unsaved']
        self.variants: int = data['variants']


class VcfProgress:
    "The last question's progress. Counts are of alleles, including each ALT separately."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Bytes read during the scan.
        self.bytes_read: int = data['bytes_read']
        # Size of the file.
        self.bytes_total: int = data['bytes_total']
        # Whether the count is final.
        self.done: bool = data['done']
        # Failed lookups.
        self.failed: int = data['failed']
        self.held: Held | None = Held(data['held']) if data.get('held') is not None else None
        # Lookups that finished.
        self.looked_up: int = data['looked_up']
        # Matching alleles.
        self.results: int = data['results']
        # Lookups still needed.
        self.to_look_up: int = data['to_look_up']
        # Undecided alleles.
        self.unknown: int = data['unknown']
        # Alleles read.
        self.variants: int = data['variants']


class Held:
    'What a page is told about lookups that got no answer.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # None while they are being tried again.
        self.again: int | None = data['again'] if data.get('again') is not None else None
        self.message: str = data['message']
        self.variants: int = data['variants']


class Unreadables:
    "The lines that can't be read."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.count: int = data['count']
        self.first: list[Unreadable] = [Unreadable(x) for x in data['first']]


class Unreadable:
    "A line that can't be read."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Its place in the text of the file, counting from 1.
        self.line: int = data['line']
        self.reason: str = data['reason']


class Plan:
    'Everything that is known before the first request.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.fault: Fault | None = Fault(data['fault']) if data.get('fault') is not None else None
        # Rows with a variant that the file hides. They are looked up too.
        self.hidden_rows: int = data['hiddenRows']
        self.no_room: Fault | None = Fault(data['noRoom']) if data.get('noRoom') is not None else None
        self.sheets: list[OneSheet] = [OneSheet(x) for x in data['sheets']]
        self.tables: list[OneTable] = [OneTable(x) for x in data['tables']]
        self.to_send: Sent = Sent(data['toSend'])


class Sent:
    'What would be sent.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.changes: int = data['changes']
        self.genes: int = data['genes']
        self.later: Later = Later(data['later'])
        # Pending input texts, once per genome build. Later questions depend on service replies.
        self.names: list[str] | None = data['names'] if data.get('names') is not None else None
        # Different rs numbers, alone or beside a change.
        self.numbers: int = data['numbers']
        self.places: int = data['places']
        # Texts with a star name such as `CYP2C9*3`.
        self.star_names: int = data['starNames']
        self.texts: int = data['texts']
        self.transcripts: int = data['transcripts']


class Later:
    'What can follow.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # The most texts that can follow.
        self.at_most: int = data['atMost']
        self.frequencies: int = data['frequencies']
        self.other_build: int = data['otherBuild']


class OneTable:
    'What would be read from one table.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.assembly: str = data['assembly']
        self.columns: list[UsedColumn] = [UsedColumn(x) for x in data['columns']]
        # Its first and its last row in the file, with what stands above its headings.
        self.from_: int = data['from']
        self.header_row: int = data['headerRow']
        # Those of them that hold variants too.
        self.left_out: list[LeftOutColumn] = [LeftOutColumn(x) for x in data['leftOut']]
        self.message: str | None = data['message'] if data.get('message') is not None else None
        # What a person has to choose before anything of it can be looked up, and why.
        self.missing: str | None = data['missing'] if data.get('missing') is not None else None
        # Columns that nothing is sent from.
        self.not_sent: list[Column] = [Column(x) for x in data['notSent']]
        # The first rows below the headings.
        self.rows: list[Any] = data['rows']
        self.to: int = data['to']


class Column:
    'A column by its heading, and as a person finds it.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Its letters in Excel, and its number in a text.
        self.column: str = data['column']
        self.heading: str = data['heading']
        self.number: int = data['number']


class LeftOutColumn:
    "A column with variants that isn't looked up."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Its letters in Excel, and its number in a text.
        self.column: str = data['column']
        self.heading: str = data['heading']
        self.holds: Any = data['holds']
        self.number: int = data['number']


class UsedColumn:
    'A column by its heading, and as a person finds it.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # Its letters in Excel, and its number in a text.
        self.column: str = data['column']
        self.heading: str = data['heading']
        # Whether something of it is sent. The table's own classification is only compared, and what is `checked` is only checked.
        self.is_sent: bool = data['isSent']
        self.number: int = data['number']
        self.use: Any = data['use']


class OneSheet:
    'A sheet of an Excel file.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # How many of its cells hold a DNA change or place, or protein changes, star names or rs numbers if it has none. A hidden sheet is read only if somebody takes it.
        self.changes: int | None = data['changes'] if data.get('changes') is not None else None
        self.is_hidden: bool = data['isHidden']
        # Whether it is the one that is read.
        self.is_taken: bool = data['isTaken']
        self.name: str = data['name']


class Fault:
    "Why something can't be done."

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.code: str = data['code']
        self.message: str = data['message']
        # What a person has to choose.
        self.missing: str | None = data['missing'] if data.get('missing') is not None else None


class Saved:
    'What a finished file is.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # How its name ends. A text keeps the ending that it had.
        self.ending: str | None = data['ending'] if data.get('ending') is not None else None
        # How many bytes it has.
        self.length: int = data['length']
        # Rows about which not everything was asked. The file says so.
        self.open: int = data['open']
        self.rows_in: int = data['rowsIn']
        self.rows_out: int = data['rowsOut']
        # The numbers in one line.
        self.summary: str = data['summary']


class Summary:
    'The numbers for all rows.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.check: int = data['check']
        # Rows that ClinVar puts into another group.
        self.differ: int = data['differ']
        # Changes that the service failed on.
        self.failed: int = data['failed']
        self.no_variant: int = data['noVariant']
        self.not_read: int = data['notRead']
        self.ok: int = data['ok']
        # Rows about which not everything was asked.
        self.open: int = data['open']
        self.remarks: list[OneRemark] = [OneRemark(x) for x in data['remarks']]
        self.rows: int = data['rows']


class OneRemark:
    'A sentence about a whole table.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.is_warning: bool = data['isWarning']
        # The choice that helps, and its value.
        self.settled_by: str | None = data['settledBy'] if data.get('settledBy') is not None else None
        self.table: int = data['table']
        self.text: str = data['text']
        self.value: str | None = data['value'] if data.get('value') is not None else None


class OneRow:
    'A row with its answer.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        # The text that a person wrote for it.
        self.corrected: str | None = data['corrected'] if data.get('corrected') is not None else None
        # Whether something about it wasn't asked yet.
        self.is_open: bool = data['isOpen']
        # The texts that were read from it, as they are sent.
        self.names: list[str] = data['names']
        self.note: str = data['note']
        self.notes: list[OneNote] = [OneNote(x) for x in data['notes']]
        # Our answer fields use their standard keys. If a heading already exists in the input, the saved file adds a suffix such as _2 to our headings. These keys stay the same.
        self.ours: dict[str, Any] = data['ours']
        # The person's own cells.
        self.own: list[str] = data['own']
        # Its number in the file, counted from 1.
        self.row: int = data['row']
        self.status: str = data['status']
        self.table: int = data['table']


class OneNote:
    'OneNote'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.is_doubt: bool = data['isDoubt']
        self.reason: str = data['reason']
        self.text: str = data['text']


class OneReason:
    'The rows with one reason to doubt.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.count: int = data['count']
        self.examples: list[Example] = [Example(x) for x in data['examples']]
        self.reason: str = data['reason']
        # The choice for a whole table that can settle it.
        self.settled_by: str | None = data['settledBy'] if data.get('settledBy') is not None else None
        # How many of them each table has.
        self.tables: list[InTable] = [InTable(x) for x in data['tables']]


class InTable:
    'InTable'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.count: int = data['count']
        self.table: int = data['table']


class Example:
    'Example'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.names: list[str] = data['names']
        self.row: int = data['row']
        self.text: str = data['text']


class Difference:
    'A row that ClinVar puts into another group than the table does.'

    def __init__(self, data: dict[str, Any]) -> None:
        self.raw = data
        self.clinvar: str = data['clinvar']
        self.names: list[str] = data['names']
        # The table's word.
        self.own: str = data['own']
        self.row: int = data['row']
        self.stars: str = data['stars']
        self.table: int = data['table']
