// The interface a page uses. Everything behind it runs in a worker that the package starts.
//
// The person's file stays in the browser. The package makes no request of any kind. The only
// thing meant for a service is `LookupBatch.body`, which holds the alleles to look up, the genome
// build, the wanted transcripts and the wanted fields: never a sample's name, a genotype or a
// line of the file.
//
// A VARIANT is one alternate allele of one row, everywhere in this file. A row with two alternate
// alleles holds two variants. A row without any, whose ALT is a dot, counts as one. A variant's
// transcripts are lines of that one variant and never add to a count. Only `Progress.summary` and
// `Progress.notes` count rows, because they are the command's own.

/**
 * Open a file. The package loads its worker and its module from its own folder and requests nothing
 * else. Resolves when its header is read, while the rows are still coming in. If something
 * is to be looked up, it rejects with the code `assembly_needed` when the header names no genome
 * build: ask the person, and open the file again with `assembly`. The code is `assembly_conflict`
 * when the header contradicts itself or `assembly`, or names another build than the two. The code
 * is `sample_needed` when the filter, the sort or a column reads a sample and the file has several:
 * choose one of the error's `samples` and reopen, or opt into `firstSample` from the start. The
 * code is `role_needed` when the question names a person, as in `father.genotype`, and nothing says
 * who that is: open the file again with `roles` or `ped`. It is `role_conflict` when `roles`, `ped`
 * and the header don't agree, and the message shows both sides. With these two, and with every other
 * message about people, `why` has the same as data, so that a page can use its own words.
 */
export function openVcf(file: File | Blob, options?: OpenOptions): Promise<Vcf>;

/** Every column: the filter's fields first, then those that only a table has. */
export function columns(): Promise<Column[]>;

/**
 * Read a filter as its conditions, so that a page needs no parser of its own. An empty text has
 * none. Rejects with a VcfError that says what is wrong, where, and what may be meant.
 */
export function readFilter(text: string): Promise<Condition[]>;

/**
 * One condition as text, with the quotes and escapes that its values need. `readFilter` reads the
 * same condition back. Rejects as `readFilter` does if a filter can't say it. To change one
 * condition, replace its `text` in the filter and leave the rest as the person wrote it.
 */
export function writeCondition(condition: Simple): Promise<string>;

export interface Column {
  name: string;
  /** What a filter compares it with. `column` can't be in a filter. */
  type: "flag" | "number" | "text" | "choice" | "terms" | "column";
  /** The names that may stand in front of it for one person's value, as in `father.depth`. */
  people?: Person["role"][];
  /** Every word that the filter knows, for a choice or for terms. */
  values?: string[];
  /** For the two ClinVar fields: the words for a variant without a classification, each for one
   *  reason. The filter takes them as it takes a term, with `has` too. They are about all of the
   *  variant's records together. `missing` finds what they find, and also some variants whose
   *  cell has a classification: one with several records of which only some have it, and one with
   *  a tumor classification without a text beside another. */
  without?: string[];
  meaning: string;
  /** A condition that uses it. */
  example?: string;
  sorts: boolean;
  /** Its header in a table. */
  column: string;
  /** False if the file alone has it. */
  looksUp: boolean;
}

/** The parts that `and` joins outside any brackets, in order. A filter with `or` outside brackets
 *  is one condition. */
export interface Condition {
  text: string;
  /** Where the text starts, counting characters from 1. */
  position: number;
  /**
   * What it says, if it is about one field and has no `or` or brackets of its own but those of a
   * list. Without this, a header can't show the condition: leave it as text.
   */
  simple?: Simple;
}

export interface Simple {
  /** The field's own name, even where the filter has another word for it. */
  field: string;
  /** A `not` stands before it. `!=` is a test of its own. */
  not: boolean;
  /** `is` for a flag such as `pass`, which has no values. `missing` has none either. A `range` has
   *  two. */
  test: "is" | "in" | "has" | "range" | "missing" | "=" | "!=" | "<" | "<=" | ">" | ">=";
  /** Without quotes, and spelled as in `Column.values` where the word is there. */
  values: string[];
  /** For `in` and `has`: the list holds `missing` too, as when a person ticks "no record". */
  orMissing?: boolean;
}

export interface OpenOptions extends Question {
  /** As `--assembly`. Counts only if the header doesn't name another. */
  assembly?: "GRCh37" | "GRCh38";
  /** As `--force-assembly`: `assembly` counts whatever the header says. Set it only when a person
   *  says that the header is wrong. `Progress.summary.read_as` then has what the header says. */
  overHeader?: boolean;
  /** Called at most ten times a second, also while nothing matches yet, and only when something in
   *  it has changed. */
  onProgress?: (progress: Progress) => void;
}

/** What a person asks. Each part means what the option of `hgvs vcf` with its name means. */
export interface Capabilities {
  assembly: "GRCh37" | "GRCh38";
  gnomad: boolean;
  hemizygotes: boolean;
  /** `clinvar_combinations` of the service's `/info`: it can tell whether ClinVar has a change in
   *  another record. Without it a variant without a record is "None found" in a filter and in
   *  `choices`, and nothing is called "No record". */
  combinations?: boolean;
  overHeader?: boolean;
}

export interface Question {
  /** The service's answer for this build. Checks filters and sorts before any lookup. */
  capabilities?: Capabilities;
  filter?: string;
  /** Keep instead the passed variants that `filter` leaves out because nobody counted their share.
   *  Looks up variants that a lookup could still rule out, without reading the file again. */
  leftOutByShare?: boolean;
  sort?: string;
  /** Whose values a field without a name in front has. Without it they are the child's or the
   *  tumor's, if somebody says who that is. */
  sample?: string;
  /** Use the first sample in header order only when this question would otherwise fail with
   *  `several_samples`. An explicit sample or a resolved child or tumor takes precedence. */
  firstSample?: boolean;
  /** Who is who. It may leave out what the header or `ped` says. */
  roles?: Roles;
  /** The text of a PED file. */
  ped?: string;
  /** Also list the variants that nobody can judge. The column `matched` says which they are. */
  keepUnknown?: boolean;
  transcripts?: "canonical" | "all" | string[];
  /** Columns of the table, by a name from `columns`. */
  columns?: string[];
}

/** Each is the name of a sample. A name is never guessed: neither the order of the samples nor a
 *  name such as TUMOR says who somebody is. */
export interface Roles {
  child?: string;
  father?: string;
  mother?: string;
  /** The child's. */
  sex?: "male" | "female";
  tumor?: string;
  normal?: string;
  /** All of this counts whatever `ped` and the header say, as when a person looks at who is who
   *  and corrects it. They still say what is left out here, if that fits. Without it, a question
   *  whose `roles` contradict them is refused with `role_conflict`. `Vcf.overruled` says what
   *  doesn't count then. */
  overrule?: boolean;
}

/** Somebody whose role is known. */
export interface Person {
  role: "child" | "father" | "mother" | "tumor" | "normal";
  sample: string;
  /** For a child, if it is known. */
  sex?: "male" | "female";
  /** Who says so: `roles`, `ped` or the header. */
  source: Source;
  /** Only there if the PED file marks the person as affected. The words about a family, such as
   *  `new_in_child`, assume that both parents are healthy. */
  affected?: true;
  /** Whether the question reads this person's values. */
  inUse: boolean;
}

export type Role = Person["role"];
export type Source = "asked" | "ped" | "header";

export interface Child {
  sample: string;
  /** If the PED file says it. */
  sex?: "male" | "female";
  /** Only there if the PED file marks the child as affected. */
  affected?: true;
}

export interface Unclear {
  role: Role;
  why: PeopleFault;
}

/** What one source says about somebody: one of a role, a sex or a name. */
export interface Statement {
  source: Source;
  role?: Role;
  /** Whose father, mother or child, if it is about another family than the one asked for. */
  of?: string;
  sex?: "male" | "female";
  /** With `parents_differ`: the parent's name. */
  name?: string;
}

/**
 * Why nobody can say who is who, or why a name can't be used. Every message about people has one.
 *
 * - `no_such_sample`: the file has no sample `name`. It has `samples`.
 * - `same_name`: `count` samples of the file are called `name`.
 * - `two_roles`: a person gave one sample two roles.
 * - `father_and_mother`: the PED file has `name` as both.
 * - `ped_lacks_child`: the PED file has no line for the child, `name`.
 * - `ped_of_others`: the PED file names none of the file's `samples`.
 * - `roles_differ`: the two statements about `name` don't fit together.
 * - `parents_differ`: `child` has two different fathers or mothers.
 * - `lines_differ`: `source` has several lines for `name`, and they differ.
 * - `sex_without_child`: `roles` has a sex, and nothing says who the child is.
 * - `not_said`: nothing says who has the role.
 * - `header_lacks`: the header gives `name` the role and doesn't know `samples`. So it may be about
 *   another file, and counts for nothing.
 * - `several_children`: a person has to choose.
 * - `parent_not_named`: `source` has a line for `child` without this parent.
 * - `not_in_file`: by `source`, `names` have the role, and no sample has such a name.
 * - `cannot_be`: `source` gives `name` the role, and `why` says what is in the way.
 * - `several_named`: the header has several for the role.
 * - `several_samples`: the `filter`, the `sort` or the `table` reads one sample's values, and the
 *   file has several `samples`. Ask with `sample`.
 * - `child_or_tumor`: the file has both, and `field` could be either's. Write `child.` or `tumor.`
 *   in front of it, or ask with `sample`.
 * - `ped_psam`, `ped_columns`, `ped_no_name`, `ped_empty`: the text isn't a PED file with six
 *   columns: family, person, father, mother, sex and affected. `line` counts from 1, and `count`
 *   is how many columns it has. A `.psam` file is PLINK 2's own, with other columns.
 */
export type PeopleFault =
  | { code: "no_such_sample"; name: string; samples: string[] }
  | { code: "same_name"; name: string; count: number }
  | { code: "two_roles"; name: string; roles: [Role, Role] }
  | { code: "father_and_mother" | "ped_lacks_child"; name: string }
  | { code: "ped_of_others"; samples: string[] }
  | { code: "roles_differ"; name: string; says: [Statement, Statement] }
  | { code: "parents_differ"; child: string; role: Role; says: [Statement, Statement] }
  | { code: "lines_differ"; name: string; source: Source }
  | { code: "sex_without_child" | "ped_empty" }
  | { code: "not_said"; role: Role }
  | { code: "header_lacks"; role: Role; name: string; samples: string[] }
  | { code: "several_children"; source: Source; children: Child[] }
  | { code: "parent_not_named"; role: Role; child: string; source: Source }
  | { code: "not_in_file"; role: Role; names: string[]; source: Source }
  | { code: "cannot_be"; role: Role; name: string; source: Source; why: PeopleFault }
  | { code: "several_named"; role: Role; names: string[] }
  | { code: "several_samples"; reader: "filter" | "sort" | "table"; samples: string[] }
  | { code: "child_or_tumor"; field: string }
  | { code: "ped_psam" | "ped_no_name"; line: number }
  | { code: "ped_columns"; line: number; count: number };

/**
 * One open file. If it is moved, changed or deleted, whatever has to read it again rejects with the
 * code `io_error` and a message for the person: a page of rows, a row, somebody else's values or a
 * save.
 * Another filter still works, because it needs only what was kept.
 */
export interface Vcf {
  /** Identifies this opening of this file for stepView counts. */
  readonly fileId: string;
  /** Null only if the header names no build and nothing has to be looked up. */
  readonly assembly: string | null;
  readonly samples: string[];
  /** Everybody whose role is known, in the order of `Person.role`, also when the question reads
   *  none of them. `ask` replaces it, because `roles` and `ped` belong to the question. */
  readonly people: Person[];
  /**
   * Whoever has a parent in the file, by the PED file or else by the header. With more than one,
   * nobody is the child until a person chooses: ask again with `roles: { child }`. The others stay
   * here, so that a person can change to them. `ask` replaces this and `unclear` too.
   */
  readonly children: Child[];
  /** Roles that nobody has although the PED file or the header says something about them, and why. */
  readonly unclear: Unclear[];
  /**
   * What the PED file or the header says that doesn't count, because `roles.overrule` lets a
   * person's own word count more: another role, parent or sex, or `ped_lacks_child` if the PED file
   * is about another family. Without `overrule` each of these is a refusal. Empty if nothing
   * disagrees. `ask` replaces it.
   */
  readonly overruled: PeopleFault[];
  /** Settles when the whole file is read. Rejects with a VcfError if it can't be. */
  readonly read: Promise<Progress>;

  /**
   * Ask something else. It runs on what was kept of the file, without reading it again. The values
   * of everybody in `people` are kept from the start. So only another `sample`, or roles that the
   * file was opened without, need a second read. It resolves once every variant that was read has
   * been looked at, which doesn't wait for lookups. It replaces the question before it, whose open calls reject with
   * the code `replaced`. Asking the same again puts back the alleles whose lookup failed.
   * The object given to `openVcf` can be asked again: `onProgress` is left out, and so are `assembly`
   * and `overHeader` with the value that the file was opened with. Any other value is refused with
   * the code `usage`, because the file has to be opened again for it.
   */
  ask(question: Question): Promise<Progress>;

  /**
   * Variants `from` to `from + count` of the results so far. They are in the file's order until
   * everything is sorted. `nextLookup` gives those of this page first, so a page that is no
   * longer shown drops out of the queue. A call that a later one overtakes rejects with
   * `replaced`. Call it again after a reply to fill the cells that wait. With `noted` the list has
   * only those of the results that have a note of the person's own.
   */
  page(from: number, count: number, options?: { noted?: boolean }): Promise<Page>;

  /** Pass the parsed /annotate reply for one variant. Missing cells are empty strings. */
  presentFrequency(reply: unknown): Promise<{ most: string; group: string; read: string; any: string }
    | Awaited<ReturnType<typeof presentVariant>> | null>;

  /**
   * Write the person's own note on a variant, replace it, or remove it with an empty text. `row` and
   * `alt` are those of its `Entry`. It works for every variant that was read, also for one that the
   * filter hides. The text has no spaces at its ends and no control characters but line breaks and
   * tabs afterwards. The note outlives every new question. It is lost when the file is closed, unless
   * a saved file has it: see `Progress.myNotes`.
   *
   * While the file is read, for the first time or for somebody else, this waits until the reading has
   * come to the row, and for no other row. Notes on one row are written in the order of the calls.
   * The code is `usage` once it is certain that there is no such variant, and `io_error` if the file
   * can't be read any more.
   */
  setNote(row: number, alt: string, text: string): Promise<void>;

  /** Every current note and pending removal, in file order. It also works when the file can't be read any more, and
   *  then it is the only way to save them. It waits for each `setNote` before it. */
  myNotes(): Promise<MyNote[]>;

  /**
   * What a header offers. It is about the variants that meet every condition on other fields, so
   * a person sees what choosing another value would give. A condition that names this field among
   * others is left out too. With `leftOutByShare: true`, every condition stays, because the list
   * is what the whole filter left out. `search` keeps the values that hold this text, in any case.
   * `most` is 200 if it isn't given.
   */
  choices(field: string, options?: { search?: string; most?: number }): Promise<Choices>;

  /**
   * What each of these filters would find, in the same order, as `ask` with it would say. The
   * question, its rows and their order stay as they are. The counts are for the same `ped`, `roles`,
   * `sample` and `transcripts` as the question, and don't look at its `filter`. `within` is a filter
   * that holds for each of them too, such as `gnomad_max_af < 0.001`. A blank filter has no condition.
   *
   * It resolves once the whole file is read. A filter that can't be asked has its `error`, and the
   * others their counts. A mistake in `within` rejects the call. A newer call or question makes an
   * open one reject with `replaced`.
   *
   * It doesn't wait for lookups. A count that still needs some isn't final, and has its numbers
   * only in `soFar`. `nextLookup` gives what is missing,
   * after everything that the question needs. Call this again with the same filters when
   * `Progress.countsToLookUp` changes: it goes on from there and answers at once. A new question
   * ends that, so after one start again.
   */
  counts(filters: string[], options?: { within?: string }): Promise<(Count | CountSoFar | { error: VcfError })[]>;

  /**
   * Who carries each variant in a family (seven circle parts), how many nobody can settle
   * (`unsettled`), how many nobody in the family carries (`none`), and where each family question
   * (`new_in_child`, `both_copies`, `x_from_mother` and, when requested, `two_hits`) stands by part.
   * Together, `parts`, `unsettled` and `none` count every variant within `within` once.
   * In all four diagrams, a plain reading in `within` follows the selected sample. Returned
   * filters name its role when known. Replay plain fields with the same sample. With no selection
   * or the default child selected, each diagram reads its own subject.
   * In all four diagrams with `two_hits`, only `whole` and `total` keep their filters because
   * another condition would retest both partners.
   *
   * Changes nothing on screen. Uses the `ped`, `roles`, `sample` and `transcripts` of the current
   * question and ignores its `filter`. A newer `familyCounts` call or a new `ask` makes an open one
   * reject with `replaced`; calls for `tumorNormalCounts`, `shareBars` and `effectBars` run beside
   * it. If `within` needs lookups, returns `{ toLookUp, soFar }` until replies arrive: send them
   * with `nextLookup` and call again when `Progress.countsToLookUp` changes.
   */
  familyCounts(options?: { within?: string }): Promise<FamilyCounts | Waiting<FamilyCounts>>;

  /**
   * Who carries each variant in a tumor and its normal sample (`tumor_only`, `both`, `normal_only`),
   * how many nobody can settle (`unsettled`), and how many neither carries (`none`). Together they
   * are all variants within `within`, each counted once. Same filter,
   * non-disturbance, waiting and replacement rules as `familyCounts`.
   */
  tumorNormalCounts(options?: { within?: string }): Promise<TumorNormalCounts | Waiting<TumorNormalCounts>>;

  /**
   * The share of reads (`allele_fraction`) of the focal sample's carried variants (the child or
   * tumor, or the chosen/sole sample when the file has no roles) within `within`, in five
   * whole-percent rounded bars (`0%`, `1-24%`, `25-44%`, `45-64%`, `65-100%`) plus `notCounted`
   * (`allele_fraction = missing`), together with `total`, the count and exact filter line of the
   * carried variants that both charts describe. When a file has both a family and a tumor, pass
   * `who: "child" | "tumor"` (otherwise refused with `sample_needed` / `child_or_tumor`). No
   * variant falls between two bars. Same filter, non-disturbance,
   * waiting and replacement rules as `familyCounts`.
   */
  shareBars(options?: { within?: string; who?: "child" | "tumor" }): Promise<ShareBars | Waiting<ShareBars>>;

  /**
   * The kinds of effects (`missense`, `frameshift`, `nonsense`, `splice_site` for `splice_donor`
   * and `splice_acceptor` only, `synonymous`, and `other` for the rest), `notCounted`
   * (`consequence = missing`) and `unknown` (`consequence = unknown`), across the same focal
   * sample's carried variants (`total`) as `shareBars`. When a file has both a family and a tumor,
   * pass `who: "child" | "tumor"` (otherwise refused with `sample_needed` / `child_or_tumor`).
   * Needs lookups: returns `{ toLookUp, soFar }` until replies arrive (`Progress.countsToLookUp`
   * tracks them). Same filter, non-disturbance and replacement rules as `familyCounts`.
   */
  effectBars(options?: { within?: string; who?: "child" | "tumor" }): Promise<EffectBars | Waiting<EffectBars>>;

  /**
   * One row exactly as the file has it. It waits for the reading to come to it, as `setNote` does,
   * and no new question ends that.
   */
  line(row: number): Promise<string>;

  /**
   * The next alleles to look up, or null when there are none to send now. Those of the shown page
   * come first, then those that the filter and the sort need, then those that `counts` and the
   * circle or chart calls need, then those of a file being saved.
   * With no filter only the shown page is looked up. Nothing is asked for until the page calls
   * this, so a person can decide first, and stop at any time. No allele is handed out twice,
   * except one that the service refused with the file's genome build, which goes out once more
   * without it, one that got no answer, when the service's data changed, when so many replies came in
   * that the oldest were dropped, or when a column, a filter or a sort needs gnomAD's frequencies
   * for the first time.
   *
   * Call it until it gives null. Do that again whenever `onProgress` is called, after another page
   * is shown, and after `save`. That is all a page has to do, also when the service is busy: the
   * package alone decides when to ask again, and gives null until then. See `Progress.held`.
   */
  nextLookup(max?: number): Promise<LookupBatch | null>;

  /** Don't wait for `Progress.held.again`: `nextLookup` hands out at once what got no answer. */
  tryNow(): Promise<void>;

  /**
   * How many results of a saved file still have to be looked up, to tell the person before it
   * starts. It answers once the filter has decided every row. 0 if the replies are all there, or if
   * the columns come from the file alone. Alleles beside a result count too in a VCF, which has
   * whole rows.
   *
   * Once `toLookUp` is 0, `refused` and `failed` are there: for how many of them the file has a
   * reason instead of an answer, as `Cell` describes. A table with chosen columns shows that only
   * in `status` and `error_message`, so tell the person.
   *
   * `hiddenNotes` is how many variants with a note the file won't have, because the filter hides them.
   * A VCF has the whole row, so there a note beside a match isn't hidden. Tell the person, and offer
   * `withHiddenNotes`.
   */
  toSave(format: "tsv" | "xlsx" | "vcf", options?: SaveOptions): Promise<ToSave>;

  /**
   * What `hgvs vcf` writes for the same question, as TSV, Excel or VCF, whatever columns the
   * page shows. A VCF keeps the file's order. It needs the reply for every result, so `nextLookup`
   * hands out what is missing while the stream is read. The stream waits for those replies, also
   * while the service is busy, and `Progress.held` says so. No cell is left empty because a reply
   * hasn't come. Call `nextLookup` until it gives null after you start, and again whenever
   * `onProgress` is called: it is called each time the file needs more lookups, as
   * `Progress.saveNeedsLookups` says. Cancel the stream to stop. A variant that was refused or failed has
   * its reason in the full table, as with the command. If the service's data changes meanwhile, the
   * stream fails with the code `data_changed`: start again.
   *
   * It begins once the file is read to its end, and has the notes that there are then. A new
   * question or save replaces it. After the last bytes, call `confirm` only when the destination
   * has committed the file. Otherwise call `abort`. Cancelling the stream while reading also stops it.
   */
  save(format: "tsv" | "xlsx" | "vcf", options?: SaveOptions): SaveStream;

  /**
   * Stop all work and free all memory. A page may call this at any moment, also while it looks
   * variants up: `nextLookup` gives null from then on, and a reply that comes later is dropped. A
   * call for something to show, such as `page`, rejects with `closed`.
   */
  close(): void;
}

/** The byte stream of one save, including its final decision. */
export interface SaveStream extends ReadableStream<Uint8Array> {
  /** Commit once after the last bytes. Returns the updated progress counts and list from myNotes().
   *  Use 0 for the opened file. Give each other destination a stable integer from 1 to
   *  4294967295. Reuse it on overwrite, even across formats. If unsure, omit it. Then the
   *  reader cannot rely on earlier files, or on this file after another save.
   *  Before the stream delivers its last bytes and closes, confirmation rejects with `replaced`.
   *  You can retry after delivery and a successful destination close. A cancelled, stale or
   *  repeated confirmation rejects with `replaced`, a closed file with `closed`. */
  confirm(target?: number): Promise<{ myNotes: NoteCounts; notes: MyNote[] }>;
  /** Stop or discard this save, even after the stream has closed. Never rejects. */
  abort(): Promise<void>;
}

export interface NoteCounts {
  /** Variants with a nonempty note now. */
  variants: number;
  /** Changes without a matching last confirmed text, including removals and overwritten copies. */
  unsaved: number;
}

export interface ToSave {
  toLookUp: number;
  /** Variants with a note that the file won't have. */
  hiddenNotes: number;
  /** Results that the service refused. */
  refused?: number;
  /** Results that the service could never answer for. */
  failed?: number;
}

export interface SaveOptions {
  /** For a table: only these columns, as `--columns` does. Without it, every column of the
   *  command's table. With chosen columns the notes are only there if `hgvs_my_note` is one of
   *  them. */
  columns?: string[];
  /** Also save the variants that the filter hides and that have a note. The file says that they
   *  don't match, in `matched` or `HGVS_matched`. One that the file's own
   *  values rule out isn't looked up, and its row says so. In a table that is sorted by what a lookup
   *  says, they come last. */
  withHiddenNotes?: boolean;
}

/** A person's own note with its variant. */
export interface MyNote {
  row: number;
  chromosome: string;
  position: number;
  ref: string;
  alt: string;
  /** Empty for a pending removal. */
  note: string;
  /** Whether this text agrees with the newest surviving file covering this allele, initially the opened file. */
  saved: boolean;
}

export interface Choices {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  /** Why no counts are available for this question. */
  omitted?: string;
  /** `file` if no condition is on another field, so that the counts are about all variants. */
  scope: "file" | "filter";
  /**
   * With counts, the most frequent first. Without, because some variants still wait for a lookup,
   * the file isn't read to its end, or so many replies came in that the oldest are gone: every word
   * the filter knows, in its own order, or else the values seen so far by the alphabet. The two ClinVar fields have one order with and without
   * counts. `clinvar`: Pathogenic, Pathogenic/Likely pathogenic, Likely pathogenic, Conflicting
   * classifications of pathogenicity, Uncertain significance, Likely benign, Benign/Likely benign,
   * Benign, then all others by name. `clinvar_tumor`: Oncogenic, Likely oncogenic, Tier I - Strong,
   * Tier II - Potential, Tier III - Unknown, Tier IV - Benign/Likely benign, Uncertain
   * significance, Likely benign, Benign, then all others by name. After them come the words of
   * `Column.without`, in their order. Without counts, "No record" or "None found" is left out,
   * whichever the service can't give. None for a number. A variant counts for each value it
   * has, as with several transcripts. A flag such as `pass` has `yes` and `no`. A field with more
   * than 100,000 different values has no counts.
   *
   * `terms` is there for the two ClinVar fields, with and without counts: the single terms that
   * `has` finds in this value, or the word itself for one of `Column.without`. Empty for a text of
   * none that the filter knows, even if it has the letters of such a word. "Pathogenic, low penetrance" has itself and "Pathogenic". So the
   * variants that `clinvar has "Pathogenic"` finds are those of every value with that term. One with
   * two records can have two of these values, and then the sum of the counts is more than it finds.
   */
  values: { value: string; count?: number; terms?: string[] }[];
  /** How many more values there are than `most`. */
  more: number;
  /**
   * Variants without a value. A filter with `missing` finds them. For the two ClinVar fields it also
   * finds a variant with several records of which only some have a classification of this kind, and
   * that one counts under its value and not here. `values` has the variants without one again, by
   * the reason for it, so don't add the two. Beside a
   * condition that needs a lookup, `genotype` has no such count, and its value `ref` has none:
   * the variants that the sample doesn't carry aren't looked up unless a filter asks for them.
   */
  missing?: number;
  /** Variants whose value nobody can find out: refused, failed, or of a kind that can't be looked
   *  up. For `clinvar_tumor` also one whose record has two classifications for tumors, one of them
   *  without a text. It counts under `missing` too, which finds it. Whether it has one of the
   *  terms is unknown to a filter, and none of the words of `Column.without` is true of it. Absent
   *  when it is 0 and without the counts. */
  unavailable?: number;
  /** For a number. Absent until it is known for all, or if no variant has one. */
  range?: { from: number; to: number };
}

/** What one filter finds, as the command counts it. The numbers are final. A row can have several
 *  variants. */
export interface Count {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  /** Variants that match, as `Progress.results`. */
  results: number;
  /** Variants that nobody can judge, as `Progress.unknown` without `keepUnknown`. */
  unknown: number;
  /** Rows with a match, as `Progress.summary.rows_kept`. */
  rows: number;
  rowsUnknown: number;
  /** Those of `rows` where the child or a parent was read badly. Only there if the filter has one of
   *  the words about a family, such as `new_in_child`, and not `well_read`. */
  rowsNotWellRead?: number;
  /** Those of `rows` where the file doesn't say how well one of them was read. As above. */
  rowsWithoutAReading?: number;
}

/** What is known before every lookup is there. Never show it as the count. `"soFar" in count` tells
 *  the two apart. */
export interface CountSoFar {
  /** Variants that still wait for a lookup. They count nowhere yet, so the numbers can only grow. */
  toLookUp: number;
  soFar: Count;
}

/** What is known before every lookup is there. Never show it as the count. `"soFar" in result`
 *  tells the two apart. */
export interface Waiting<T> {
  /** Variants that still wait for a lookup. They count nowhere yet, so the numbers can only grow. */
  toLookUp: number;
  soFar: T;
}

/** One named circle part or chart bar. The filter is empty with `two_hits`. */
export interface Slice<Id extends string = string> {
  id: Id;
  count: number;
  filter: string;
}

/** One unnamed bucket (`whole`, `unsettled`, `none`, `passedTumorOnly`, `total`, `notCounted` or `unknown`) with its count. With `two_hits`, only `whole` and `total` keep their filters. */
export interface Bucket {
  count: number;
  filter: string;
}

export type FamilyPart =
  | "child_only"
  | "child_father"
  | "child_mother"
  | "all_three"
  | "father_only"
  | "mother_only"
  | "father_mother";

export type TumorNormalPart = "tumor_only" | "both" | "normal_only";
export type ShareBar = "0%" | "1-24%" | "25-44%" | "45-64%" | "65-100%";
export type EffectBar = "missense" | "frameshift" | "nonsense" | "splice_site" | "synonymous" | "other";

/** One family question by part. All question filters are empty when `within` includes `two_hits`. */
export interface QuestionCounts {
  id: "new_in_child" | "both_copies" | "x_from_mother" | "two_hits";
  filter: string;
  wellReadFilter: string;
  notWellReadFilter: string;
  withoutAReadingFilter: string;
  unknownFilter: string;
  count: number;
  wellRead: number;
  notWellRead: number;
  withoutAReading: number;
  unknown: number;
  byPart: Partial<Record<FamilyPart | "unsettled" | "none", number>>;
  wellReadByPart: Partial<Record<FamilyPart | "unsettled" | "none", number>>;
  unknownByPart: Partial<Record<FamilyPart | "unsettled" | "none", number>>;
}

/** Family circle counts. */
export interface FamilyCounts {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  /** Every variant within `within` (`parts`, `unsettled`, and `none` together) with its exact filter line. */
  whole: Bucket;
  parts: Slice<FamilyPart>[];
  unsettled: Bucket;
  /** Variants carried by nobody in the family (`0/0` in all three). */
  none: Bucket;
  questions: QuestionCounts[];
  twoHitsOmitted?: string;
}

/** Tumor and normal circle counts. */
export interface TumorNormalCounts {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  /** Every variant within `within` (`parts`, `unsettled`, and `none` together) with its exact filter line. */
  whole: Bucket;
  parts: Slice<TumorNormalPart>[];
  unsettled: Bucket;
  /** Variants carried by neither tumor nor normal (`0/0` in both). */
  none: Bucket;
  /** Variants that passed the caller's checks (`pass`) and only the tumor carries. */
  passedTumorOnly: Bucket;
}

/** Share-of-reads chart bars. */
export interface ShareBars {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  sample?: string;
  /** Variants carried by `sample` within `within` (the population shared with `EffectBars`), with their exact filter line. */
  total: Bucket;
  bars: Slice<ShareBar>[];
  notCounted: Bucket;
}

export interface EffectBars {
  /** Failed lookups for this result, omitted when zero. */
  failed?: number;
  sample?: string;
  /** Variants carried by `sample` within `within` (the population shared with `ShareBars`), with their exact filter line. */
  total: Bucket;
  bars: Slice<EffectBar>[];
  notCounted: Bucket;
  /** Variants whose consequence could not be looked up (`consequence = unknown`). */
  unknown: Bucket;
}

export interface LookupBatch {
  /** The body of one POST to `/annotate`, complete. Send it as it is, as often as you like. */
  readonly body: string;
  readonly alleles: number;
  /**
   * Hand over the reply, whatever its status, with its `Retry-After` header if it has one. A batch
   * that held too much comes back in smaller ones from `nextLookup`. If the service says nothing
   * about the variants themselves, because it is busy or broken or refuses the whole request, they
   * wait and are looked up again: see `Progress.held`. A page must not send the batch again itself.
   *
   * If the data on the service is another release than before, everything that was looked up is
   * dropped and handed out again, so that no result mixes two releases. The file isn't read again.
   * `Progress.notes` says so. A late reply from the release before is not used.
   */
  reply(status: number, body: string, retryAfter?: string | null): Promise<void>;
  /** No reply came. Its alleles wait as above. `message` is for the person, and is "The service
   *  can't be reached." if it isn't given. */
  failed(message?: string): Promise<void>;
}

export interface Progress {
  /** The very object passed to ask or openVcf. Progress may arrive before ask resolves. */
  readonly question: Question;
  bytesRead: number;
  bytesTotal: number;
  /** The file is read, every variant is decided, and the results have their order. */
  done: boolean;
  /** Variants read so far. */
  variants: number;
  /** Those that match the filter, or all without one. */
  results: number;
  /** Those that `page` and a saved table have: the ones that match, and with `keepUnknown` the
   *  unknown ones too. */
  listed: number;
  /** Whether `results` is the last word: the file is read, and the filter has decided every
   *  variant. Until then it is the number so far, also when it is 0. */
  decided: boolean;
  /**
   * Lookups that got no answer, because the service is busy, broken or out of reach. Absent when
   * all is well. The variants still count in `toLookUp`, and their cells say `waiting`. The package
   * tries again by itself, waits longer each time, and never sooner than the service asks. Then
   * `onProgress` is called, and `nextLookup` has a batch again. `again` is that time, as
   * `Date.now()` counts it, and absent while a new try is on its way. Also without a filter, for
   * the shown page, and for a file being saved.
   */
  held?: { variants: number; message: string; again?: number };
  /** `nextLookup` has a batch for the file that is being saved. A long file needs its lookups a
   *  part at a time, so this comes and goes until the stream ends. */
  saveNeedsLookups?: true;
  /** Lookups that `counts`, `familyCounts`, `tumorNormalCounts`, `shareBars` or `effectBars` still
   *  wait for. Absent when it is 0. */
  countsToLookUp?: number;
  /** Variants that nobody can judge, because a value is missing or there is no answer to a lookup.
   *  They never count as results, also not beside a match in the same row. They are listed only
   *  with `keepUnknown`. `summary.alleles_unknown_reasons` has the number for each reason. */
  unknown: number;
  /** Alleles that the filter or the sort still needs, those on their way included. Those of a
   *  shown page don't count here. */
  toLookUp: number;
  /** Alleles that the filter or the sort needed and that have an answer, refused ones included. */
  lookedUp: number;
  /** Alleles whose lookup failed five times, while the service answered. The service being busy or
   *  out of reach never counts here. */
  failed: number;
  /**
   * What the first condition leaves, then the first two, and so on. A variant that still waits for
   * a lookup counts until it is ruled out, so while `toLookUp` isn't 0 a number can fall. One that
   * a later condition on the file's own values rules out is never looked up. If the number holds
   * such variants, `atMost` is there, and the condition may leave fewer. Conditions that need no
   * lookup, written first, have exact numbers.
   */
  conditions: { text: string; variants: number; atMost?: true }[];
  /**
   * Classifications close to one that the filter asks for, and how many variants are left out only
   * because of each, in the order that `Choices.values` has for ClinVar. Close are those that combine it with another, as
   * `Pathogenic/Likely pathogenic` does for `Pathogenic`. For an inherited disease these are close
   * too, alone or combined: `Likely pathogenic` to `Pathogenic` and the other way round, the same
   * for `Likely benign` and `Benign`, and `Conflicting classifications of pathogenicity` to all
   * four and to `Uncertain significance`. One that the filter takes, or rules out with `not`, is
   * never here.
   *
   * `term` is for a condition with `has`: added to its list, it takes this classification in. It is
   * one that the filter asks for already, if the classification holds one, and then `has` in place
   * of `=` or `in` is enough. Else it is the close one. Other classifications with the same term
   * come along, and two entries can have the same one. For `=` and `in` add `value`. `term` is
   * absent if no term that the filter knows would do.
   */
  related: { field: string; value: string; variants: number; term?: string }[];
  /** Lines that can't be read. The rest of the file still opens, where the command would stop.
   *  `first` holds up to 1,000. Lines count from 1, with the header. */
  unreadable: { count: number; first: { line: number; reason: string }[] };
  /** The command's own notes, word for word, and one if the service's data changed. They are about
   *  the rows so far until `decided`. */
  notes: string[];
  /** Ask before the person leaves with unsaved changes or outstanding setNote calls.
   *  Only confirmed saves count. A VCF covers whole rows, a table just the alleles it
   *  includes and only if it has the note column. A table replaces tabs and line breaks
   *  with spaces, so the original text counts as unsaved until another file holds it. */
  myNotes: NoteCounts;
  /** As `Vcf.people`, `Vcf.children`, `Vcf.unclear` and `Vcf.overruled`. */
  people: Person[];
  children: Child[];
  unclear: Unclear[];
  overruled: PeopleFault[];
  /** The counts of the command's own summary, by the same names, such as `rows_kept`. Without
   *  `lines_not_matching`, which is about a whole table: see `Entry.answers`.
   *
   *  `family` is there if the filter or a column has a word about a family, such as `new_in_child`.
   *  Of `places_checked`, the child's genotype can't come from these parents in
   *  `places_not_inherited`. `not_inherited` says what that means, and is absent if nothing could
   *  be checked. `many` is more than one in 20 and at least five: ask the person to check who is
   *  who. `none` and `few`, at most one in 20 as in every family, need at least 25 places. Else it
   *  is `unsure`: too few places to tell, so don't say that the parents fit. If more than one in 20
   *  don't fit, ask the person to check who is who here too. Places of one gene are inherited
   *  together, so in a file with one gene or a small stretch `none` or `few` doesn't show that the
   *  parents fit: among 25 neighbors 21% of strangers show nothing wrong, against 1.2% among 25
   *  places from all over the genome. `needs` lists what a person can say so that more rows get an
   *  answer: `sex`, `assembly`.
   *
   *  `gnomad_cannot_say` is there if the filter asks how common a variant is: `{ alleles, filter,
   *  filter_finds_others?, reasons }`. So many variants meet the rest of the filter and are left out
   *  because gnomAD can't say how common they are. `filter` finds them, and others too if
   *  `filter_finds_others` is true. `reasons` has the number for each reason.
   *
   *  `caller_somatic` is a sentence naming the fields used for the caller's decision or explaining
   *  why the header cannot establish one. It appears when a filter or column asks for it.
   *
   *  `share_not_counted` is there if the filter leaves out, or may leave out, variants that the
   *  caller passed with a share of its own, although the file counts no read for them, so that
   *  their `allele_fraction` is 0: `{ alleles?, maybe?, samples }`. `alleles` are definite and
   *  `maybe` depend on unlooked-up fields. A sample is named in `samples` if opening its share
   *  beside some set of the other doubtful shares changes the answer. Ask again with
   *  `leftOutByShare: true` beside the same `filter` to look up the rest and list the exact ones,
   *  without reading the file again. None of these is in the results.
   *
   *  `share_from_the_caller` is there if the answer for some alleles hangs, or may hang, on a
   *  share that is the caller's own, because the file has no count of reads:
   *  `{ alleles?, maybe?, samples }`.
   *
   *  `clinvar_elsewhere` is there if the filter leaves rows out that ClinVar has only in another
   *  record: `{ only_together?, as_haplotype? }`, the number of rows for each.
   *
   *  `other_assembly` is there if a variant doesn't fit the build that was asked for but fits the
   *  other one: `{ assembly, misfits, compared, likely, note, add }`. Of `compared` rows, `misfits`
   *  fit only `assembly`. That is about what was looked up so far, and without a filter or a sort
   *  that looks something up it is about the rows shown. With `likely` the whole file seems to be on
   *  `assembly`. `note` says it in a sentence. A person can then open the file again with
   *  `assembly` and `overHeader`. `add` is the command's option.
   *
   *  `wrong_bases` is there in its place if the other build doesn't explain the misfits:
   *  `{ misfits, fit_neither?, compared, note }`. The bases may be from the gene's other strand, or
   *  REF and ALT swapped. `note` says so, and names the other build too if most misfits fit there.
   *
   *  `read_as` is there, from the start, if `overHeader` was needed: `{ assembly, header_says }`. */
  summary: Record<string, unknown>;
}

export interface Page {
  /** The very object passed to ask or openVcf for these rows. */
  readonly question: Question;
  /** The names that `columns` asked for, as they were typed, such as `position`. Without `columns`
   *  the headers of the command's full table, such as `pos`. */
  header: string[];
  entries: Entry[];
  /** The same number as `Progress.listed`. */
  total: number;
}

export interface Entry {
  /** Other changes on the opposite copy, only for the two_hits filter. When either change
   *  overlaps several genes, gene names one they share. */
  partners?: {row: number, change: string, gene?: string}[];
  /** The number of its row in the file, for `line`. */
  row: number;
  /** The alternate allele, because a row can be here twice. */
  alt: string;
  /** As the service names it, such as `chr17|43093844|G|A`. Null if it can't be looked up. */
  name: string | null;
  /** The person's own note. Absent if there is none. */
  note?: string;
  /** As in MyNote. False for a removal still to save, true if both texts are empty. */
  saved: boolean;
  /** The lines of the command's table: one, or one for each transcript asked for. Each has a cell
   *  for every column of the header. */
  lines: Cell[][];
  /**
   * What the filter says about each line. Only there if the lines may differ: they show transcripts,
   * and the filter asks about a gene, a transcript, a consequence or a protein. The variant is here
   * because of a line with `yes`, or else of `matchedElsewhere`. Those with `no` are its other
   * transcripts.
   */
  answers?: ("yes" | "no" | "unknown")[];
  /**
   * Transcripts that match the filter and have no line here, for example because a filter names one
   * that isn't the gene's canonical one. `transcript` is null if only the gene is known: it has no
   * canonical transcript, and no others were asked for. Absent if there is none.
   */
  matchedElsewhere?: { gene: string; transcript: string | null }[];
}

/**
 * A value, empty if the file or the service has none, or why there is none:
 * `waiting`: not looked up yet. `none`: looked up, and there is no record of this change alone. If
 * ClinVar has it only together with others or as a haplotype, or lists a name of it for another
 * change, the reason says so in a few words, to show in place of "no record". Those words, the
 * ones for a cell without a reason and the one for an empty ClinVar cell are in
 * `ViewerWords.without`, and a filter takes them. `refused`: the service
 * refused this allele, as when its reference base is wrong. `failed`: the service answered, but
 * five times had a fault with this allele. It may work another time. `skipped`: an allele
 * of this kind can't be looked up. The last three always have a reason.
 */
export type Cell =
  | string
  | { state: "waiting" | "none" | "unknown" | "refused" | "failed" | "skipped"; reason?: string };

/**
 * The message has the same words as the command's, without its advice to update the program. One
 * about a file that is no VCF at all begins with "This isn't a VCF." The place counts characters
 * from 1.
 *
 * Codes: `invalid_filter`, `invalid_sort`, `invalid_columns`, `usage`, `invalid_vcf`,
 * `assembly_needed`, `assembly_conflict`, `sample_needed`, `role_needed`, `role_conflict`,
 * `invalid_ped`, `load_failed`, `xlsx`, `io_error`, `data_changed`, `replaced`, `closed`, `out_of_memory`,
 * and those of the service.
 *
 * `xlsx` means the table cannot fit in one workbook. Offer TSV instead.
 * `load_failed` means that one of the package's own files didn't arrive. The next call loads them
 * again, so the page can offer to try once more.
 */
export class VcfError extends Error {
  /** On refusal of an ask, the question still in force, even if its answer is pending. */
  readonly question?: Question;
  code: string;
  position?: number;
  length?: number;
  suggestion?: string;
  /** With `sample_needed` and `role_needed`: the file's samples, in its order. */
  samples?: string[];
  /** With `role_needed`: the role that nobody has. */
  role?: Role;
  /** With every message about who is who, or about the name of a sample: what it says, as data. */
  why?: PeopleFault;
}

/** Labels and ordered choices keyed by column, part, bar or answer. */
export interface ViewerWords {
  labels: Record<string, string>;
  groups: Record<string, string[]>;
  first: string[];
  common: string[];
  more: Record<string, string[]>;
  shares: string[];
  usual: string[];
  all: Record<string, string[]>;
  terms: Record<string, string[]>;
  people: Record<string, string>;
  leftOut: string[];
  /** Explains the star on a frequency in a group that Rare leaves out. */
  frequencyStar: string;
  /** What a ClinVar cell without a classification says, in the words of the filter. `none` is for
   *  the state `none` without a reason, or `unsure` if the service can't tell whether ClinVar has
   *  the change in another record. `empty` is for an empty cell: a record without a classification
   *  of this kind. `all` has every word, as `Column.without`. */
  without: { none: string; unsure: string; empty: string; all: string[] };
  states: Record<string, string>;
  answers: Record<string, string>;
  why: Record<string, string>;
  roles: Record<Person["role"], string>;
  home: Record<"family" | "pair", string>;
  tab: Record<"family" | "pair", string>;
  parts: Record<string, string>;
  asks: Record<string, [string, string]>;
  doubts: Record<string, string>;
  bars: Record<"share" | "effect", { title: string; names: Record<string, string> }>;
  notes: Record<"X" | "Y" | "MT", string>;
  copies: Record<string, string>;
}
export function viewerWords(): Promise<ViewerWords>;

/** Frequencies are fractions. Omit absent counts, which differ from zero. */
export function presentVariant(variant: {
  shares?: number[]; chromosome?: string; position?: number; assembly?: "GRCh37" | "GRCh38";
  people?: Roles; role?: Person["role"]; genotype?: string; depth?: number; alleleFraction?: number; xFromMother?: boolean;
  /** For the common cell, supply gnomad, gnomad_any_group_af and gnomad_any_group. */
  gnomad?: "seen" | "zero" | "not_seen" | "not_covered";
  anyGroupAf?: number; anyGroup?: string;
  two?: number; one?: number; most?: number; read?: number; leftOut?: number;
}): Promise<{
  common: string;
  /** Explains not_seen or zero in an opened row, even when the frequency is unknown. */
  frequencyExplanation?: string;
  percent: string[]; reading?: string; note?: string; copies: string; higher?: string;
}>;

type FamilyQuestion = "new_in_child" | "both_copies" | "x_from_mother";
export type ViewPart = FamilyPart | TumorNormalPart | "unsettled" | "none"
  | FamilyQuestion | `${FamilyQuestion}-${"badly" | "unread" | "unknown"}`;

interface ViewState {
  part?: ViewPart;
  page: number;
  keepUnknown: boolean;
  onlyNotes: boolean;
  /** Last readable text, exactly as typed. */
  own: string;
  draft?: { text: string; reason: string };
  added: Simple[];
  groups: ("All pathogenic" | "All benign")[];
  /** Copy from Vcf.fileId to accept counts from that reader. */
  fileId?: string;
  share?: ShareBar | "missing";
  effect?: EffectBar | "missing" | "unknown";
  rare: boolean;
  people: Roles;
  /** Choose the tumor when both diagrams are available. */
  pair: boolean;
  sample?: string;
  sort: string;
  build?: Capabilities;
  combinations: boolean;
  /** Local file names for the command. */
  file: string;
  ped?: string;
  openRow?: string;
  leftOutByShare: boolean;
}

/** Keep the whole value between steps. The current state fits at cursor in trail. */
export interface View extends ViewState {
  trail: ViewState[];
  cursor: number;
}

export type ViewAction =
  | { type: "show" | "home" | "rare" | "clear" | "keep" | "notes" | "leftOut" | "back" | "forward" }
  | { type: "type" | "unsaid"; text: string }
  | { type: "add"; condition: Simple }
  | { type: "replace"; index: number; condition: Simple }
  | { type: "remove"; index: number }
  | { type: "group"; name: "All pathogenic" | "All benign" }
  | { type: "part"; id: ViewPart }
  | { type: "share"; id: ShareBar | "missing" }
  | { type: "effect"; id: EffectBar | "missing" | "unknown" }
  | { type: "people"; people: Roles; ped?: string }
  | { type: "pair"; pair: boolean }
  | { type: "sample"; sample: string }
  | { type: "build"; build: Capabilities }
  | { type: "sort"; sort: string }
  | { type: "row"; row: string }
  | { type: "page"; page: number };

export interface ViewChange {
  view: View;
  history: "push" | "replace" | "pop" | "forward";
  /** How many entries to go back, zero unless history is pop. */
  pop: number;
  conditions: {
    kind: "own" | "part" | "share" | "effect" | "rare";
    name: string;
    editable: boolean;
    /** Index into Progress.conditions, after the whole part or bar. */
    at: number;
    /** Exact number left by the visible conditions through this one, when known. */
    leaves?: number;
  }[];
  /** Absent when the service cannot answer this question on this build. */
  filter?: string;
  command?: string;
  /** Why this question has no equivalent command. */
  noCommand?: string;
  error?: string;
}

/** Start with the fields you know. Pass the returned view to the next call. */
export function stepView(view: Partial<View>, action: ViewAction, progress?: Progress): Promise<ViewChange>;
