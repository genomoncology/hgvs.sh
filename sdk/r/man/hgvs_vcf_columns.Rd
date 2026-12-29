% Generated from schemas/*.json. Do not edit.
\name{hgvs_vcf_columns}
\alias{hgvs_vcf_columns}
\title{Columns for an indexed VCF}
\description{A named vector of R storage types for \code{hgvs_vcf_rows}. A column with gaps has a character companion ending in \code{_state} giving the reason for each NA.}
\usage{hgvs_vcf_columns}
\format{A named character vector.}
\details{\describe{
\item{\code{allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{alt} (character)}{This alternate allele. Put one such as "<DEL>" in quotes.}
\item{\code{alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{assembly} (character)}{The reference assembly of the lookup.}
\item{\code{both_copies} (logical)}{The child has two copies of this allele, one from each parent, and each parent has one. No on X, except on the ends that Y has too, and on Y and MT. Needs the child and both parents.}
\item{\code{caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{caller_somatic} (logical)}{The caller passed this change as somatic in a tumor and normal pair. Reads Mutect2 or DRAGEN FILTER, Strelka2 SOMATIC, VarDict STATUS or VarScan2 SS. Filtered calls give no. Use caller_somatic = missing when the header or the row cannot tell.}
\item{\code{canonical} (character)}{Whether this is the default transcript of its gene.}
\item{\code{canonical_set} (character)}{Where the default transcripts come from, such as mane.}
\item{\code{catalog} (character)}{Where the transcript comes from, such as refseq.}
\item{\code{child.allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{child.alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{child.caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{child.depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{child.genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{child.gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{chosen_version} (character)}{The version of a default transcript that NCBI chose, if it is another one.}
\item{\code{chromosome} (character)}{The CHROM column. 17 and chr17 are the same, and so are M and MT.}
\item{\code{clinvar} (character)}{Looked up. The whole text of ClinVar's classification for inherited disease. ClinVar joins several terms with / or ; as in "Pathogenic/Likely pathogenic". Their order doesn't matter, and Likely_pathogenic works too. = and in compare the whole text. has finds one of its terms, alone or with others, and "Pathogenic, low penetrance" counts as Pathogenic too. A variant that ClinVar doesn't list is kept by not clinvar = "Benign" and found by clinvar = missing. So is one that ClinVar lists only together with others or as a haplotype, because it has no classification of its own. The summary counts those that a filter leaves out for that. The words for no value split missing into its reasons, as in clinvar = "No record". "None found" stands for that if the service can't tell whether ClinVar has the variant in another record, and then nobody can judge "No record". "No classification" is a record without an inherited one.}
\item{\code{clinvar.records.classifications} (character)}{Every ClinVar classification with its kind, as in germline:Benign&oncogenicity:Oncogenic. The column clinvar holds only the inherited one, without its kind, and clinvar_tumor the others.}
\item{\code{clinvar.records.classifications.review_status} (character)}{ClinVar's review status for each of those, in words.}
\item{\code{clinvar.records.classifications.statements} (character)}{What a tumor tier is about, with the number of submissions, and every other tier that a submission gives. It is empty if the service doesn't say.}
\item{\code{clinvar.status} (character)}{Says no_match when ClinVar has no record, and where ClinVar has the variant instead if it lists it only together with others or as a haplotype.}
\item{\code{clinvar_id} (character)}{Looked up. ClinVar's VariationID.}
\item{\code{clinvar_stars} (character)}{Looked up. ClinVar's review stars, 0 to 4, for the inherited classification.}
\item{\code{clinvar_tumor} (character)}{Looked up. The whole text of ClinVar's somatic clinical impact or oncogenicity classification, or with has one of its terms. The words for no value are those of clinvar, and "No classification" is a record without one for tumors.}
\item{\code{clinvar_tumor_stars} (character)}{Looked up. ClinVar's review stars, 0 to 4, for the somatic clinical impact and the oncogenicity classification. If a record has both, a filter and a sort use the higher number, so with clinvar_tumor = "Oncogenic" it may be the clinical impact one's. A table shows both, in the order of clinvar_tumor, as in 2&1.}
\item{\code{clinvar_tumor_use} (character)}{Looked up. What the tier in clinvar_tumor is about. A tier can have several uses, and this finds any of them. The kinds diagnosis, outlook and therapy find every use of their kind. Resistance to a drug has as high a tier as response to one, so name the use if it matters. A lower tier's uses aren't here. It is missing for a variant without a tier, and unknown if the service doesn't say.}
\item{\code{consequence} (character)}{Looked up. The main effect on a transcript. A filter also matches every reported effect by word, Sequence Ontology name or code, such as splice_region, splice_region_variant or SO:0001630. unknown finds variants whose lookup was refused, failed or skipped, distinct from missing where the service returned none. A variant can match consequence = missense (or missing) and consequence = unknown at once when one transcript has an answer and another failed, and this unknown is a real match rather than a variant the filter couldn't judge (alleles_unknown).}
\item{\code{depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{error_code} (character)}{Why the lookup failed, as a code.}
\item{\code{error_message} (character)}{The same in words, or why there was no lookup.}
\item{\code{father.allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{father.alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{father.caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{father.depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{father.genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{father.gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{filter} (character)}{Any name in the FILTER column, such as PASS. Missing when it is a dot.}
\item{\code{gene} (character)}{Looked up. The gene symbol of a transcript. A filter also matches the current symbol when the service supplies it.}
\item{\code{genes_without_canonical} (character)}{The genes here that have no default transcript.}
\item{\code{genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{gnomad} (character)}{Looked up. What gnomAD's exomes say about the variant. seen: somebody has it. zero: gnomAD lists it, but no reading of it passed the checks. not_seen: gnomAD checked this spot well in many people and saw it in none. not_covered: gnomAD can't say, for example because it read hardly anyone here, so all of its numbers are missing. For zero and not_seen, every frequency and every number of people is 0, except gnomad_max_af on zero and gnomad_any_group_af on zero. Both need a large enough group to report 0.}
\item{\code{gnomad_af} (double)}{Looked up. The frequency among all alleles that gnomAD read, from 0 to 1. A variant can be common in one group and rare here.}
\item{\code{gnomad_any_group} (character)}{Looked up. The group with the frequency in gnomad_any_group_af. A tie favors a group that rare counts over Finnish (fin), Ashkenazi Jewish (asj) or remaining people (remaining). Missing for a zero or missing frequency.}
\item{\code{gnomad_any_group_af} (double)}{Looked up. The highest frequency, from 0 to 1, across all nine gnomAD groups with at least 2,000 alleles each, including the three that rare leaves out. Missing if none that large reports a frequency. Always 0 for not_seen.}
\item{\code{gnomad_hemi} (integer)}{Looked up. The people in gnomAD with one X or one Y who have the variant on it. Missing for a variant seen on another chromosome, or in the ends that X and Y share, so add or gnomad_hemi = missing to keep those.}
\item{\code{gnomad_hom} (integer)}{Looked up. The people in gnomAD who have the variant on both copies. People with one X or one Y aren't among them: see gnomad_hemi.}
\item{\code{gnomad_left_out_af} (double)}{Looked up. The highest frequency among the groups that gnomAD leaves out of its highest one: Finnish, Ashkenazi Jewish and remaining people.}
\item{\code{gnomad_max_af} (double)}{Looked up. The highest frequency, from 0 to 1, among gnomAD's groups with at least 2,000 alleles, or among the smaller ones if no group that large has a frequency. Then it is missing, not 0, if nobody in the smaller ones has the variant. It can differ from the highest group on gnomAD's site, which may be one of a few people. Finnish, Ashkenazi Jewish and remaining people don't count here, as at gnomAD: see gnomad_left_out_af.}
\item{\code{gnomad_max_an} (integer)}{Looked up. The alleles that gnomAD read in that group. Under 2,000, a high frequency can come from a few people. Missing if none of the groups has the variant.}
\item{\code{gnomad_max_group} (character)}{Looked up. The group with the frequency in gnomad_max_af: African and African American (afr), Admixed American (amr), East Asian (eas), Middle Eastern (mid), non-Finnish European (nfe) or South Asian (sas). Missing if none of them has the variant.}
\item{\code{gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{hgvs_c} (character)}{The name of the change on the transcript, c. or n.}
\item{\code{hgvs_g} (character)}{The genomic name of the change.}
\item{\code{hgvs_my_note} (character)}{A person's own note on this variant, from the INFO field HGVS_my_note.}
\item{\code{id} (character)}{Any name in the ID column. A row without one is kept by not id = rs1 and found by id = missing.}
\item{\code{input} (character)}{The variant as it was sent.}
\item{\code{label} (character)}{Why the transcript is preferred, such as mane_select.}
\item{\code{location.number} (integer)}{Which exon or intron it is.}
\item{\code{location.region} (character)}{Whether the change is in an exon or an intron.}
\item{\code{location.total} (integer)}{How many exons or introns the transcript has.}
\item{\code{mane_ensembl} (character)}{The matching Ensembl transcript in MANE.}
\item{\code{matched} (character)}{What the filter says about this line: yes, no or unknown. A line says no when the filter kept the variant for another of its transcripts. Only with --filter.}
\item{\code{mother.allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{mother.alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{mother.caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{mother.depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{mother.genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{mother.gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{name.error_code} (character)}{Why the change has no name on this transcript, as a code.}
\item{\code{name.error_message} (character)}{The same in words.}
\item{\code{names_available} (integer)}{How many transcripts the variant lies on, shown or not.}
\item{\code{new_in_child} (logical)}{The child has this allele, on one copy or on two, and no parent who could pass it on does: neither of them, only the mother for a boy's X and for MT, only the father for Y. Needs the child and both parents. Unknown where a genotype that decides is missing. On autosomes, new_in_child and genotype = het asks for one copy only, as GATK and slivar do; it leaves out a boy's single copy on X or Y and a homoplasmic call on MT, which read as hom.}
\item{\code{normal.allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{normal.alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{normal.caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{normal.depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{normal.genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{normal.gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{pass} (logical)}{FILTER is PASS. Missing when it is a dot, because no filter was run.}
\item{\code{position} (integer)}{The POS column, where the row starts. A range includes both ends.}
\item{\code{protein} (character)}{Looked up. The change in the protein. V600E, Val600Glu and "p.(Val600Glu)" are the same.}
\item{\code{protein.prediction} (character)}{Whether the change in the protein is known, unknown, absent or refused.}
\item{\code{quality} (double)}{The QUAL column.}
\item{\code{rare} (logical)}{Looked up. Short for gnomad_max_af < 0.01 or gnomad_max_an < 2000, and unknown where neither is true and either is missing or unknown. Those two don't look at Finnish, Ashkenazi Jewish and remaining people; gnomad_left_out_af has theirs.}
\item{\code{ref} (character)}{The REF column.}
\item{\code{releases} (character)}{The releases of the data that the answer comes from.}
\item{\code{row} (integer)}{The place of the row in the file, counting from 1.}
\item{\code{so_terms} (character)}{The consequence as Sequence Ontology codes.}
\item{\code{status} (character)}{What came of the lookup: ok, error or not_looked_up.}
\item{\code{strand} (character)}{The strand that the transcript is on, + or -.}
\item{\code{transcript} (character)}{Looked up. A transcript, with or without its version. A filter that names one looks at every transcript of the variant. Any other looks at those that --transcripts asks for: the canonical one of each gene unless you say otherwise, and all of them for a gene that has none.}
\item{\code{tumor.allele_fraction} (double)}{Share of the sample's reads with this allele, from 0 to 1: the reads that show it, out of all that show the reference or one of the row's alleles. Where the file has no count of reads it is the caller's own share, and the summary says so. Never the population frequency in INFO.}
\item{\code{tumor.alt_reads} (integer)}{How many of the sample's reads show this allele: from AD, or from the fields that Strelka2 and VarScan2 write in its place.}
\item{\code{tumor.caller_fraction} (double)}{The same share as the caller states it, in AF, VAF or FREQ. It can differ from allele_fraction. Mutect2 writes an estimate, which is above 0 even if no read shows the allele.}
\item{\code{tumor.depth} (double)}{Reads at this place in the sample: DP, or the reads for all alleles of the row where a file has no DP.}
\item{\code{tumor.genotype} (character)}{The sample's genotype (GT) for this allele: het if some copies have it, hom if all do, ref if none does, any for every state including missing. Asking for genotype = any lifts the limit to alleles the sample carries on lookups; another person's any, such as father.genotype = any, doesn't. So ref means no copy of this allele, even when the sample carries another one. A half-called genotype such as ./1 counts as missing. hgvs treats a genotype as missing when DP is zero and no AD entry is positive, or when FORMAT omits DP and AD lists only zeros.}
\item{\code{tumor.gq} (double)}{The sample's genotype quality (GQ).}
\item{\code{warnings} (character)}{The service's warnings about this allele, once each. Empty after a lookup with no warnings.}
\item{\code{well_read} (logical)}{The readings of the child and both parents are good, whatever else the filter asks. Only the mother isn't asked on Y, because she has none. Quality 20 and depth 6. On a single X or Y, quality 10 and, for a man called without the allele, 3 reads are enough. 20 to 80\% of the reads for one of two copies, and for a single X or Y more than 75\%, or more than 30\% if it is new in the child. At most one read in all of those called without the allele. Slivar differs in places, and docs/details.md says where and why.}
\item{\code{x_from_mother} (logical)}{A boy has this allele on X, his mother has one copy and his father none. Needs the child and both parents, and the child's sex.}
}}
\examples{
hgvs_vcf_columns[c("chromosome", "position", "pass")]
}
