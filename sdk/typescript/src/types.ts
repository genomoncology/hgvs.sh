// Generated from schemas/*.json. Do not edit.
/** Typed response interfaces, literal unions, and call options matching schemas/*.json. */

export type EditKind = "sub" | "del" | "ins" | "dup" | "delins" | "inv" | "identity";
export type NamePrediction = "known" | "unknown" | "absent" | "refused";
export type Prediction = "known" | "unknown" | "absent";
export type Region = "exon" | "intron";
export type Shift = "3prime" | "5prime";
export type Strand = "+" | "-";
export type TranscriptsMode = "canonical" | "all";
export type ParChromosome = "X" | "Y";
/** Which kind of answer a search gave. `unknown` is newer than this package. */
export type SearchKind = "changes" | "readings" | "variant" | "number" | "unknown";

/** A part of an answer. `more` has the fields that are newer than this package, as the service sent them. */
export interface Part {
  readonly more?: Readonly<Record<string, unknown>>;
}

export interface Problem extends Part {
  readonly code: string;
  readonly message: string;
  readonly details?: unknown;
  readonly requestId?: string;
  readonly docsUrl?: string;
}

export interface ItemError extends Part {
  readonly ok: false;
  readonly status: "error";
  readonly input: string;
  readonly error: Problem;
}

export interface ServiceLimits extends Part {
  readonly maxBatchSize: number;
  readonly maxHgvsLen: number;
  readonly maxIndelSpan: number;
  readonly maxLiteralInsertLen: number;
  readonly maxBodyBytes: number;
  /** Longest `transcripts` list in one request, when the service reports it. */
  readonly maxTranscripts?: number;
}

export interface AssemblyInfo extends Part {
  readonly name: string;
  readonly sources: readonly string[];
  readonly fields: readonly string[];
  readonly releases: Readonly<Record<string, string>>;
  readonly catalogs: readonly string[];
  readonly transcriptRanking: boolean;
}

export interface ServiceInfo extends Part {
  readonly version: string;
  readonly assemblies: readonly AssemblyInfo[];
  readonly transports: readonly string[];
  readonly limits: ServiceLimits;
  readonly fields?: Readonly<Record<string, string>>;
}

export interface ParseResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly syntax: string;
  readonly hgvs: string;
  readonly accession?: string;
  readonly molecule: string;
  readonly location?: Readonly<Record<string, unknown>>;
  readonly edit: Readonly<Record<string, unknown>>;
  readonly predicted: boolean;
}

export interface ValidationIssue extends Part {
  readonly code: "invalid_input" | "reference_mismatch";
  readonly message: string;
}

export interface ValidationResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly assembly: string;
  readonly valid: boolean;
  readonly syntaxOk: boolean;
  readonly referenceOk: boolean | null;
  readonly issues: readonly ValidationIssue[];
  readonly expectedRef?: string;
  readonly observedRef?: string;
  /** The other build, if the written bases fit there at the same number. They can fit by chance. */
  readonly matchingAssembly?: string;
  /** The name to send with that build, if you mean it. */
  readonly matchingName?: string;
  readonly readAs?: ReadAs;
}

export interface AlleleKey extends Part {
  readonly chrom: string;
  readonly pos: number;
  readonly ref: string;
  readonly alt: string;
}

export interface NormalizeResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly assembly: string;
  /** Nuclear (g.) or mitochondrial (m.) genomic name. With shift="5prime",
   * the left-shifted spelling is not the HGVS name. HGVS shifts to the 3' end. */
  readonly hgvsG: string;
  readonly shift: Shift;
  readonly alleleKey: AlleleKey;
  readonly editKind: EditKind;
  readonly movedBy: number;
  readonly leftBound: number;
  readonly rightBound: number;
  readonly address?: string;
  readonly readAs?: ReadAs;
}

export interface GToCResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly assembly: string;
  readonly canonicalSet?: string;
  readonly releases: Readonly<Record<string, string>>;
  /** Nuclear (g.) or mitochondrial (m.) genomic name. */
  readonly hgvsG: string;
  readonly transcript: string;
  readonly catalog: string;
  readonly gene: string;
  readonly strand: Strand;
  readonly canonical: boolean;
  /** First applicable designation in order of priority.
   * `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical),
   * `refseq_select` (NCBI RefSeq Select outside MANE), `listed` (private service list).
   * Other text is preserved. The default is indicated separately by `canonical`.
   */
  readonly label?: string;
  /** Paired MANE Ensembl accession, when present. */
  readonly maneEnsembl?: string;
  readonly chosenVersion?: string;
  /** Coding (c.) or noncoding (n.) transcript name. */
  readonly hgvsC: string;
  readonly location?: NameLocation;
  readonly address?: string;
  readonly fromSpliceSite?: number;
  readonly geneToday?: string;
  readonly readAs?: ReadAs;
}

export interface CToGResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly assembly: string;
  readonly releases: Readonly<Record<string, string>>;
  /** Nuclear (g.) or mitochondrial (m.) genomic name. */
  readonly hgvsG: string;
  readonly alleleKey: AlleleKey;
  readonly address?: string;
  readonly readAs?: ReadAs;
}

export interface ProteinProjectionResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly input: string;
  readonly assembly: string;
  readonly releases: Readonly<Record<string, string>>;
  readonly transcript: string;
  readonly protein: ProjectedProtein;
  readonly consequence: string;
  readonly soTerms: readonly string[];
  readonly codon?: number;
  readonly location?: NameLocation;
  readonly readAs?: ReadAs;
}

export interface ProjectedProtein extends Part {
  readonly prediction: Prediction;
  readonly hgvsP?: string;
}

export interface ProteinPrediction extends Part {
  readonly prediction: NamePrediction;
  readonly hgvsP?: string;
  readonly error?: Problem;
}

export interface NameLocation extends Part {
  readonly region?: Region;
  readonly number?: number;
  readonly total?: number;
}

/**
 * What to know about a name on a transcript. `other_bases` means that the genome has other bases there than
 * the transcript, so a paper can have another name for the change.
 */
export interface NameNote extends Part {
  readonly code: string;
  /** The same as a sentence. */
  readonly message: string;
}

export interface TranscriptName extends Part {
  readonly transcript: string;
  readonly catalog?: string;
  readonly gene: string;
  readonly strand?: Strand;
  readonly canonical: boolean;
  /** First applicable designation in order of priority.
   * `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical),
   * `refseq_select` (NCBI RefSeq Select outside MANE), `listed` (private service list).
   * Other text is preserved. The default is indicated separately by `canonical`.
   */
  readonly label?: string;
  /** Paired MANE Ensembl accession, when present. */
  readonly maneEnsembl?: string;
  readonly chosenVersion?: string;
  /** Coding (c.) or noncoding (n.) transcript name. */
  readonly hgvsC?: string;
  readonly error?: Problem;
  /** What to know about the name, such as that the genome has other bases there. */
  readonly note?: NameNote;
  readonly protein?: ProteinPrediction;
  /** Same meaning as in `cToP`, when the service sends it. */
  readonly consequence?: string;
  /** Sequence Ontology identifiers, when the service sends them. An empty array means no term matches. */
  readonly soTerms?: readonly string[];
  readonly location?: NameLocation;
  readonly fromSpliceSite?: number;
  readonly geneToday?: string;
}

export interface ClinVarClassification extends Part {
  /** `germline`, `somatic_clinical_impact` or `oncogenicity`. */
  readonly kind: string;
  readonly text: string | null;
  readonly reviewStatus?: string;
  /** What the tier of one submission is about, such as `therapeutic`. Only a submission has it. */
  readonly assertionType?: string;
  /** What that submission says there, such as `resistance`. */
  readonly clinicalSignificance?: string;
  /** What the submissions behind a tumor tier are about. Only a `somatic_clinical_impact` summary has it, and only from a service that says so. */
  readonly statements?: readonly ClinVarStatement[];
}

/** How many submissions give a tumor tier for the same use, in ClinVar's words. A new word can come. */
export interface ClinVarStatement extends Part {
  readonly text: string | null;
  /** `diagnostic`, `prognostic` or `therapeutic`. Left out when ClinVar gives no use. */
  readonly assertionType?: string;
  /** Which way, such as `poor outcome` or `resistance`. */
  readonly clinicalSignificance?: string;
  readonly submissions: number;
}

/** One condition that ClinVar lists for a variant, with the kinds of classification it has there. */
export interface ClinVarCondition extends Part {
  readonly accession: string;
  readonly kinds: readonly string[];
  readonly names: readonly string[];
}

/** What one submitter told ClinVar about a variant. */
export interface ClinVarSubmission extends Part {
  readonly submitter: string | null;
  readonly classifications: readonly ClinVarClassification[];
  readonly origins: readonly string[];
  /** `null` when the service can't tell them from what the submitter saw in its patients. */
  readonly conditions: readonly string[] | null;
}

/** Tumor findings among submissions filed as inherited disease. */
export interface SomaticOnly extends Part {
  readonly count: number;
  readonly total: number;
  readonly message: string;
}

export interface ClinVarRecord extends Part {
  readonly variantId: number;
  readonly classifications?: readonly ClinVarClassification[];
  /** Only when `clinvar.records.conditions` is asked for by name. */
  readonly conditions?: readonly ClinVarCondition[];
  /** Only when `clinvar.records.submissions` is asked for by name. */
  readonly submissions?: readonly ClinVarSubmission[];
  /** How many submissions ClinVar has. Only a search gives it. */
  readonly submissionCount?: number;
  readonly somaticOnly?: SomaticOnly;
}

/** Another change of a combination. */
export interface ClinVarPartner extends Part {
  readonly variantId: number;
  /** ClinVar's name for it. */
  readonly name: string;
  /** The exact name to send for it. Missing when it has no exact place on this build. */
  readonly variant?: string;
  readonly address?: string;
}

/** One haplotype or genotype of several changes. */
export interface ClinVarCombination extends Part {
  readonly variantId: number;
  /** The other changes. Empty when ClinVar names none. */
  readonly with: readonly ClinVarPartner[];
}

/** Where ClinVar has a change that it lists only together with others. It classifies the combination and not the change. */
export interface OnlyTogether extends Part {
  /** The change's own record, which has no classification. */
  readonly variantId: number;
  readonly combinations: readonly ClinVarCombination[];
}

/** A named haplotype that is one change alone, such as CYP2C19*10. ClinVar classifies the haplotype and not the change. */
export interface AsHaplotype extends Part {
  readonly variantId: number;
  readonly name: string;
  /** The kind of its classification, such as `drug_response`. */
  readonly classifiedFor?: string;
}

/**
 * A record that ClinVar lists under a name of the variant, and that isn't the variant's own. Its
 * classification isn't here, because it isn't the variant's.
 */
export interface ListedByName extends Part {
  readonly variantId: number;
  /** The name in ClinVar that means the variant. */
  readonly name: string;
  /** The change that the record is about. It's another one, unless there is a `place`. */
  readonly change?: string;
  /**
   * Why nothing says that it's another change. `none`: ClinVar gives the record no place on the
   * genome. `not_exact`: it gives no exact one. `other_build`: it gives one on the other build alone.
   * `not_compared`: the service can't compare the two. `no_change`: neither the name nor what the
   * record is about changes the genome. A newer service can send another word.
   */
  readonly place?: string;
  /** How many bases the record changes, where ClinVar gives the size in place of an exact change. */
  readonly bases?: number;
}

/**
 * The records of a change, or `no_match` when none classifies the change itself. ClinVar can still
 * have it only together with others or as a haplotype, so show `clinvarElsewhere(clinvar)` in place
 * of "no record". Both fields are missing if the service doesn't say.
 *
 * `listedByName` has the records that ClinVar lists under a name of the variant, and that aren't its
 * own. It can stand beside `records` too. Say it before the classification, because somebody who
 * typed that name may mean the other change.
 */
export interface ClinVar extends Part {
  readonly records?: readonly ClinVarRecord[];
  readonly status?: "no_match";
  readonly onlyTogether?: OnlyTogether;
  readonly asHaplotype?: AsHaplotype;
  readonly listedByName?: readonly ListedByName[];
  /** On a miss, why the record at this place may describe another change. */
  readonly atPlace?: AtPlace;
}

/** A record at this genomic place that may belong to another change on the typed transcript. */
export interface AtPlace extends Part {
  /** The service's explanation. */
  readonly message: string;
  /** Path to the genomic place. */
  readonly address: string;
  /** The change there on the typed transcript, when known. */
  readonly hgvsC?: string;
}

/** Which of its four answers gnomAD gives.
 * `seen`: somebody has the variant. `zero`: gnomAD lists it, but no reading of it passed the checks.
 * `not_seen`: gnomAD checked this spot well in many people and saw it in none.
 * `not_covered`: gnomAD can't say.
 */
export type GnomadStatus = "seen" | "zero" | "not_seen" | "not_covered";

/** What gnomAD counted in one group of people. */
export interface GnomadGroup extends Part {
  readonly group: string;
  readonly alleleCount: number;
  readonly alleleNumber: number;
  /** `null` when gnomAD gives none. */
  readonly frequency: number | null;
  /** Leaves out people with a single X or Y, who are in `hemizygotes`. */
  readonly homozygotes: number | null;
  /** People with a single X or Y. Missing except on X and Y outside their shared ends. */
  readonly hemizygotes?: number;
}

/** How common a variant is in gnomAD's exomes. Every field but `status` comes only when asked for. */
export interface Gnomad extends Part {
  readonly status: GnomadStatus;
  /** Why gnomAD can't say. Only with `not_covered`. */
  readonly reason?: string;
  readonly alleleCount?: number;
  readonly alleleNumber?: number;
  readonly frequency?: number;
  /** Leaves out people with a single X or Y, who are in `hemizygotes`. */
  readonly homozygotes?: number;
  /** People with a single X or Y. Missing except on X and Y outside their shared ends. */
  readonly hemizygotes?: number;
  /** gnomAD's own choice, which may be a group in which few people were read. `null` when it names none. */
  readonly highest?: GnomadGroup | null;
  readonly groups?: readonly GnomadGroup[];
  readonly warnings?: readonly string[];
}

/**
 * Another place that a position without its genome build can mean. The number is another place on the other
 * build, and the written bases fit there too.
 */
export interface SameNumber extends Part {
  readonly assembly: string;
  readonly hgvsG: string;
  /** Its gene there, and its name on that gene's default transcript, if one lies there. */
  readonly gene?: string;
  readonly hgvsC?: string;
  /** The same as a sentence. */
  readonly message: string;
}

/** What to ask to open a line: `fields`, and perhaps `transcripts`, for the same variant, or an `address`. */
export interface OpenWith extends Part {
  readonly fields?: readonly string[];
  readonly transcripts?: string;
  readonly address?: string;
}

/** One line of what the page of a variant says at a glance. `openLine` asks for the rest. */
export interface SummaryLine extends Part {
  /** What the line is about, in one word, such as `frequency`, `inherited` or `gene`. A new source brings a new word. */
  readonly about: string;
  /** For people. The words can change. */
  readonly finding: string;
  readonly warnings?: readonly string[];
  readonly rest?: string;
  readonly source?: string;
  /** The word of `Gnomad.status`, on the line about `frequency`. */
  readonly status?: string;
  readonly open?: OpenWith;
  readonly otherGenes?: readonly string[];
  readonly otherBuild?: string;
}

/** Something that the service doesn't have, so nobody looked for it. */
export interface NotHeld extends Part {
  readonly about: string;
  readonly finding: string;
}

export interface AnnotationResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly assembly: string;
  readonly canonicalSet?: string;
  readonly releases: Readonly<Record<string, string>>;
  readonly input: string;
  /** Nuclear (g.) or mitochondrial (m.) genomic name. */
  readonly hgvsG: string;
  readonly names?: readonly TranscriptName[];
  readonly namesAvailable?: number;
  readonly genesWithoutCanonical?: readonly string[];
  readonly canonical?: TranscriptName;
  readonly clinvar?: ClinVar;
  /** Only when `gnomad` or a path under it is asked for by name. */
  readonly gnomad?: Gnomad;
  /** Only for a position without its genome build that fits the other build too. Left out when you name the build. */
  readonly sameNumberOnOtherBuild?: SameNumber;
  readonly address?: string;
  /** What the service doesn't have. Comes with a `summary`. */
  readonly notHeld?: readonly NotHeld[];
  /** The sources that were searched without finding anything. Comes with a `summary`. */
  readonly nothingFound?: readonly SummaryLine[];
  readonly readAs?: ReadAs;
  /** What the variant is at a glance. One variant has it unless you choose `fields` or all transcripts, a list when you ask for `summary`. Missing from an older service. */
  readonly summary?: readonly SummaryLine[];
}

/** One change among several listed under the same number. */
export interface NumberedVariant extends Part {
  readonly variantId?: number;
  readonly gene?: string;
  readonly hgvsG?: string;
  readonly address?: string;
  readonly addressOnY?: string;
  readonly hgvsGOnY?: string;
  readonly hgvsC?: string;
  readonly hgvsP?: string;
  readonly clinvarName?: string;
  /** The other build when this one has no place for the change. */
  readonly onlyOn?: string;
  readonly clinvar?: ClinVar;
}

/** One DNA change that gives the protein change. */
export interface DnaChange extends Part {
  readonly basesChanged: number;
  readonly transcript: string;
  /** Whether that is the gene's default transcript. */
  readonly canonical: boolean;
  readonly hgvsC: string;
  readonly hgvsP: string;
  /** Missing when the change has no single place on the genome. `error` then says why. */
  readonly hgvsG?: string;
  /** The same change on Y, for a gene that is on both X and Y. */
  readonly hgvsGOnY?: string;
  /** How many of the new bases this genome already has. ClinVar isn't looked up then. */
  readonly basesInReference?: number;
  readonly clinvar?: ClinVar;
  readonly error?: Problem;
  readonly address?: string;
  readonly addressOnY?: string;
  readonly fromSpliceSite?: number;
}

/** What the default transcript has where the name fits only on another one. */
export interface CanonicalHas extends Part {
  readonly transcript: string;
  /** Missing when that transcript's protein is shorter. */
  readonly aminoAcid?: string;
}

/** The same name in an older count, which left out the first amino acids. */
export interface OlderCount extends Part {
  readonly leftOut: number;
  /** The name in today's count, ready to search for. */
  readonly variant: string;
  /** ClinVar's records of that change. Missing when it has none. */
  readonly clinvar?: ClinVar;
}

/** Another variant that ClinVar lists under the name that was sent. */
export interface AlsoListed extends Part {
  /** The name, as ClinVar lists it. */
  readonly name: string;
  /** The exact name of today, ready to send. */
  readonly variant: string;
  /** Its protein change today, as ClinVar writes it. */
  readonly protein?: string;
  readonly clinvar?: ClinVar;
}

/** One of several meanings of a name, as for the `X` in `KRAS G12X`, or the only one of a name in another count. */
export interface Reading extends Part {
  /** `stop`, `any_change`, `another_count` for a number that isn't today's (`SOD1 D90A` is D91A), or a word that is newer than this package. */
  readonly means: string;
  /** The name with only this meaning, ready to search for. */
  readonly variant: string;
  /** How many amino acids the count of the name leaves out, for `another_count`. */
  readonly leftOut?: number;
  /** The name as ClinVar lists it for this change, for `another_count`. */
  readonly clinvarLists?: string;
  readonly gene?: string;
  readonly fitsCanonical?: boolean;
  readonly canonicalHas?: CanonicalHas;
  readonly olderCount?: readonly OlderCount[];
  /** Other variants that ClinVar lists under this name. */
  readonly alsoListed?: readonly AlsoListed[];
  readonly changes?: readonly DnaChange[];
}

/** The same DNA change on another transcript of the gene, at another place. */
export interface OtherPlace extends Part {
  /** The name on the other transcript. */
  readonly name: string;
  readonly hgvsG: string;
  /** The path of its page. */
  readonly address: string;
  /** ClinVar's classification, if it has one. */
  readonly classification?: string;
}

/** Where else the DNA change of a name fits, on other transcripts of its gene. */
export interface OtherPlaces extends Part {
  /** How many other places ClinVar lists. If the name has a protein change, it agrees there too. 0 means that the service compared and found none. */
  readonly count: number;
  /** The one with the most severe classification. */
  readonly first?: OtherPlace;
}

/** How a name from a paper was read, and what in it agrees or wasn't compared. */
export interface ReadAs extends Part {
  /** The exact name that was looked up. */
  readonly name: string;
  readonly assembly: string;
  /** `text` when the name states its build, and otherwise `request`. */
  readonly assemblyFrom: string;
  /** The name states no transcript, so the gene's default one was taken. */
  readonly choseDefaultTranscript: boolean;
  readonly proteinAgrees?: boolean;
  /** A transcript on which it agrees, when the gene's default one has another protein change there. Others can agree too. Don't say only that it agrees. */
  readonly proteinAgreesOn?: string;
  readonly rsidAgrees?: boolean;
  /** Another build on which the same position and bases fit. */
  readonly alsoFits?: string;
  /** Parts of the name that nobody compared with the variant. */
  readonly notCompared?: readonly string[];
  /** The text as ClinVar lists it, if it's an older name of this variant. */
  readonly oldName?: string;
  /** What an older name would mean by today's numbers: another variant than this one. */
  readonly byTodaysNumbers?: string;
  /** What the service says about this reading, in sentences for people. */
  readonly said?: readonly string[];
  /** Other variants that ClinVar lists under the text. */
  readonly alsoListed?: readonly AlsoListed[];
  /** Where else the change fits. Missing if the name states a transcript, or if the service didn't compare. */
  readonly otherPlaces?: OtherPlaces;
}

/** The change that stands out and why, in the service's words. */
export interface StandsOut extends Part {
  /** Path of the change in the list. */
  readonly address: string;
  /** Why the service singled it out. */
  readonly because: string;
}

/** What a name can mean. `kind` says which of the fields to read. With `unknown`, all are in `more`. */
export interface SearchResult extends Part {
  readonly ok: true;
  readonly status: "ok";
  readonly kind: SearchKind;
  readonly assembly: string;
  readonly canonicalSet?: string;
  readonly releases: Readonly<Record<string, string>>;
  readonly input: string;
  /** With `changes`: the gene, and whether the name fits on its default transcript. */
  readonly gene?: string;
  readonly fitsCanonical?: boolean;
  readonly canonicalHas?: CanonicalHas;
  readonly olderCount?: readonly OlderCount[];
  /** Other variants that ClinVar lists under this name. */
  readonly alsoListed?: readonly AlsoListed[];
  /** The DNA changes that give the protein change. */
  readonly changes?: readonly DnaChange[];
  /** Several meanings, each with its own changes. */
  readonly readings?: readonly Reading[];
  /** With `variant`: how the name was read, and then the fields of an annotation. */
  readonly readAs?: ReadAs;
  readonly hgvsG?: string;
  readonly names?: readonly TranscriptName[];
  readonly namesAvailable?: number;
  readonly genesWithoutCanonical?: readonly string[];
  readonly clinvar?: ClinVar;
  /** Only for a position without its genome build that fits the other build too. Left out when you name the build. */
  readonly sameNumberOnOtherBuild?: SameNumber;
  readonly address?: string;
  /** The change the service singles out among `changes` or `readings`, if any. */
  readonly answer?: StandsOut;
  /** Records for combinations that also have the number. */
  readonly combinations?: readonly number[];
  readonly geneToday?: string;
  readonly number?: string;
  /** All changes sharing `number`, in service order. */
  readonly variants?: readonly NumberedVariant[];
}

/** How many submissions give a tumor tier for the same use. */
export interface GeneStatement extends Part {
  readonly text: string | null;
  readonly assertionType?: string;
  readonly clinicalSignificance?: string;
  readonly submissions: number;
}

/** One of ClinVar's classifications of a gene's variant. Only a `somatic_clinical_impact` one has `statements`. */
export interface GeneClassification extends Part {
  /** `germline`, `somatic_clinical_impact`, `oncogenicity` or `no_classification`. */
  readonly kind: string;
  readonly text: string | null;
  readonly reviewStatus?: string;
  readonly statements?: readonly GeneStatement[];
  /** How many submissions are of this kind. */
  readonly submissions?: number;
}

/** ClinVar's record of one of a gene's variants. */
export interface GeneRecord extends Part {
  readonly variantId: number;
  readonly classifications: readonly GeneClassification[];
  readonly submissions: number;
  readonly listedByName?: readonly ListedByName[];
  readonly somaticOnly?: SomaticOnly;
}

/** A predicted protein change. `prediction` says whether there is a name for it. */
export interface GeneProtein extends Part {
  readonly prediction: string;
  readonly hgvsP?: string;
}

/** The exon or intron that a variant lies in. */
export interface GeneLocation extends Part {
  readonly region: string;
  readonly number?: number;
  readonly total?: number;
}

/** A variant's name on a gene's transcript. */
export interface GeneVariantName extends Part {
  readonly transcript: string;
  readonly canonical: boolean;
  readonly hgvsC?: string;
  readonly protein?: GeneProtein;
  readonly consequence?: string;
  readonly soTerms?: readonly string[];
  readonly location?: GeneLocation;
  readonly fromSpliceSite?: number;
}

/** One of a gene's variants, with its name on the gene's transcript and ClinVar's record. */
export interface GeneVariant extends Part {
  /** From `geneVariants`, these five are there. For a variant to read first, the `Gene` has them. */
  readonly input?: string;
  readonly gene?: string;
  readonly assembly?: string;
  readonly canonicalSet?: string;
  readonly releases?: Readonly<Record<string, string>>;
  readonly hgvsG: string;
  /** The same change on Y, where X and Y are alike. */
  readonly hgvsGOnY?: string;
  readonly position: number;
  /** Left out when the change can't be named on a transcript of this gene. */
  readonly name?: GeneVariantName;
  /** `clinvar`, or `transcripts` when only a transcript of this gene holds the change. */
  readonly geneFrom: string;
  /** The genes that hold this variant, when this gene doesn't. */
  readonly liesIn?: readonly string[];
  readonly clinvar: GeneRecord;
  /** The service's address for everything about this variant. */
  readonly address: string;
}

/** How many variants have a tumor tier for one use. */
export interface GeneUse extends Part {
  readonly assertionType?: string;
  readonly clinicalSignificance?: string;
  readonly variants: number;
}

/** How many variants of a gene have one classification. A variant with two uses is in both. */
export interface GeneCount extends Part {
  /** `germline`, `somatic_clinical_impact` or `oncogenicity`. */
  readonly kind: string;
  readonly text: string;
  readonly variants: number;
  readonly uses?: readonly GeneUse[];
}

/** A gene's variants by classification, and up to ten to read first, in the service's order. */
export interface GeneGroup extends Part {
  readonly counts: readonly GeneCount[];
  readonly top: readonly GeneVariant[];
}

/** Who puts the listed variants into a gene. */
export interface GeneOrigins extends Part {
  readonly clinvar: number;
  readonly transcripts: number;
}

/** Variants that ClinVar puts into a gene, and that lie in another one. */
export interface GeneNeighbors extends Part {
  readonly variants: number;
  readonly pathogenic: number;
  readonly genes: readonly string[];
}

/** How many of ClinVar's records are left out for one reason, such as `no_exact_place`. */
export interface GeneReason extends Part {
  readonly reason: string;
  readonly variants: number;
}

/** A transcript of a gene. */
export interface GeneTranscript extends Part {
  readonly transcript: string;
  readonly canonical: boolean;
  readonly catalog: string;
  readonly strand: string;
  readonly label?: string;
  readonly maneEnsembl?: string;
  readonly protein?: string;
}

/** What ClinVar holds for a gene. */
export interface Gene extends Part {
  readonly ok: true;
  readonly status: "ok";
  /** The gene as it was typed. */
  readonly input?: string;
  /** The service's own symbol for it. */
  readonly gene: string;
  /** ClinVar's symbols for it, when they are others. */
  readonly clinvarNames?: readonly string[];
  readonly assembly: string;
  readonly canonicalSet?: string;
  readonly releases: Readonly<Record<string, string>>;
  /** How many variants `geneVariants` gives. */
  readonly variants: number;
  readonly geneFrom: GeneOrigins;
  readonly inOtherGenes?: GeneNeighbors;
  readonly pages: number;
  readonly inherited: GeneGroup;
  readonly tumor: GeneGroup;
  readonly withoutClassification: number;
  /** Records for this gene that the list can't have, by reason. */
  readonly notListed: readonly GeneReason[];
  /** Records of the whole release that name no gene of the service. Some may be about this one. */
  readonly withoutGene: readonly GeneReason[];
  readonly all?: string;
  readonly transcripts: readonly GeneTranscript[];
}

export interface ClientOptions {
  url?: string;
  config?: string;
  profile?: string;
  assembly?: string;
  fields?: Iterable<string>;
  batchSize?: number;
  parallel?: number;
  maxRetries?: number;
  timeoutMs?: number;
  apiKey?: string;
  /** Allow a plain `http://` address that isn't on this computer. Others on the network can read what is sent. */
  allowInsecureHttp?: boolean;
}

export interface CallOptions {
  signal?: AbortSignal;
}

export interface ValidateOptions extends CallOptions {
  assembly?: string;
  checkRef?: boolean;
}

export interface NormalizeOptions extends CallOptions {
  assembly?: string;
  shift?: Shift;
}

export interface SearchOptions extends CallOptions {
  assembly?: string;
}

export interface GeneOptions extends CallOptions {
  assembly?: string;
}

export interface TranscriptsOptions extends CallOptions {
  assembly?: string;
}

export interface GToCOptions extends CallOptions {
  transcript?: string;
  assembly?: string;
  normalize?: boolean;
}

export interface CToGOptions extends CallOptions {
  assembly?: string;
  inPar?: ParChromosome;
  normalize?: boolean;
}

export interface CToPOptions extends CallOptions {
  assembly?: string;
  threeLetter?: boolean;
  predicted?: boolean;
}

export interface AnnotateOptions extends CallOptions {
  assembly?: string;
  transcripts?: TranscriptsMode | Iterable<string>;
  fields?: Iterable<string>;
}

export interface HgvsClient {
  close(): void;
  info(options?: CallOptions): Promise<ServiceInfo>;

  parse(variant: string, options?: CallOptions): Promise<ParseResult>;
  parse(variants: Iterable<string>, options?: CallOptions): Promise<Array<ParseResult | ItemError>>;

  validate(variant: string, options?: ValidateOptions): Promise<ValidationResult>;
  validate(
    variants: Iterable<string>,
    options?: ValidateOptions,
  ): Promise<Array<ValidationResult | ItemError>>;

  normalize(variant: string, options?: NormalizeOptions): Promise<NormalizeResult>;
  normalize(
    variants: Iterable<string>,
    options?: NormalizeOptions,
  ): Promise<Array<NormalizeResult | ItemError>>;

  search(variant: string, options?: SearchOptions): Promise<SearchResult>;
  search(
    variants: Iterable<string>,
    options?: SearchOptions,
  ): Promise<Array<SearchResult | ItemError>>;

  gene(gene: string, options?: GeneOptions): Promise<Gene>;
  geneVariants(
    gene: string,
    options?: GeneOptions,
  ): AsyncGenerator<GeneVariant, void, undefined>;

  transcripts(variant: string, options?: TranscriptsOptions): Promise<AnnotationResult>;
  transcripts(
    variants: Iterable<string>,
    options?: TranscriptsOptions,
  ): Promise<Array<AnnotationResult | ItemError>>;

  gToC(variant: string, options?: GToCOptions): Promise<GToCResult>;
  gToC(
    variants: Iterable<string>,
    options?: GToCOptions,
  ): Promise<Array<GToCResult | ItemError>>;

  cToG(variant: string, options?: CToGOptions): Promise<CToGResult>;
  cToG(
    variants: Iterable<string>,
    options?: CToGOptions,
  ): Promise<Array<CToGResult | ItemError>>;

  cToP(variant: string, options?: CToPOptions): Promise<ProteinProjectionResult>;
  cToP(
    variants: Iterable<string>,
    options?: CToPOptions,
  ): Promise<Array<ProteinProjectionResult | ItemError>>;

  annotate(variant: string, options?: AnnotateOptions): Promise<AnnotationResult>;
  annotate(
    variants: Iterable<string>,
    options?: AnnotateOptions,
  ): Promise<Array<AnnotationResult | ItemError>>;

  annotateStream(
    variants: Iterable<string> | AsyncIterable<string>,
    options?: AnnotateOptions,
  ): AsyncGenerator<AnnotationResult | ItemError, void, undefined>;

  openLine(
    answer: AnnotationResult,
    line: SummaryLine,
    options?: CallOptions,
  ): Promise<AnnotationResult | Gene>;
}
