// The interface a page uses. Everything behind it runs in a worker that the package starts.
//
// The person's file stays in the browser. The package makes no request of any kind but for its own
// files. The only things meant for a service are `Lookup.path` and `Lookup.body`. They hold genes,
// transcripts, changes and places, each written anew from what was read, and never another cell, a
// heading or the name of the file.
//
// Rows are counted from 1, as a person sees them in the file. Tables are counted from 0.

/**
 * Open an Excel, CSV or TSV file, or a pasted table. Resolves when the sheet with the most DNA
 * changes is found. Nothing is asked or sent. Rejects with the code `not_a_table` and the reason,
 * also for a file with a password, an old Excel file or an empty one.
 */
export function openTable(file: File | Blob | string, options?: OpenOptions): Promise<Table>;

export interface OpenOptions {
  /** The build of a table that names none and for which nobody chose one. GRCh38 if left out. */
  assembly?: Assembly;
  /** Whether cells have commas between them if nothing else tells. By the name of the file if left out. */
  isCsv?: boolean;
}

export type Assembly = "GRCh37" | "GRCh38";

export interface Table {
  /** The sheets of an Excel file. A text has none. */
  readonly sheets: Sheet[];

  /**
   * Read the table with these choices, and say what would be sent. Nothing is sent. Call it after
   * every choice. What was answered and what a person corrected stay, so only new texts go out.
   *
   * Rejects with `no_sheet` or `bad_choice`. A table that needs a choice is no error: see
   * `PlannedTable.missing`. A call that a newer one overtakes rejects with `replaced`.
   */
  plan(choices?: Choices): Promise<Plan>;

  /** What to say to a person before anything goes to the service at the address `to`. */
  question(to: string): Promise<Question>;

  /** Up to count of the question's texts from start (zero-based), once per build, including retries. */
  pending(start: number, count: number): Promise<{ assembly: string; text: string }[]>;

  /**
   * A person saw what `question` says of this plan, and said yes. With a row, it is a yes to what
   * they wrote for that one with `correct`, and counts only if they said yes to the service before.
   * It holds for a name made of their text and of the cells of this row that are sent. A gene from
   * another row, or from a column that nobody said yes to yet, needs a yes to the whole question, and
   * so does another plan that sends something else.
   */
  agree(row?: number): Promise<void>;

  /**
   * The next request to send, with up to `most` texts, 100 if left out. Null when nothing is left,
   * and then there is no reason to contact the service. With a `row`, only what that one needs.
   * Rejects with `not_agreed` in place of a request that nobody said yes to. Show the question then.
   *
   * Later questions depend on the answers to the first ones and come out of the same call. A page
   * can have several requests open at once, as many as the command has: this waits for a reply when
   * there are enough.
   *
   * After a failure it waits before it gives the next one, at least as long as the service asked. After five in a row, or at once if trying
   * again can't help, it rejects with `service_failed`. All answers stay, and another call goes on
   * where it stopped. It rejects with `nothing_to_ask` if `Plan.fault` is there.
   *
   * With several open, it waits as long as only their replies can tell what is next. So don't wait
   * for it before you have replied to at least one.
   */
  nextLookup(options?: { row?: number; most?: number }): Promise<Lookup | null>;

  progress(): Promise<Progress>;

  /** Ask again for the texts that the service failed on. Then go on with `nextLookup`, also for one
   *  row. Until there is an answer, each row says what failed. */
  retry(): Promise<void>;

  /** Why rows are doubtful or not read, with the rows counted. First come the reasons that one
   *  choice for a whole table can settle. A row with two reasons counts for both. */
  reasons(): Promise<ReasonGroup[]>;

  /** Rows with their answers, also while the lookup goes on. */
  rows(which?: Which): Promise<{ count: number; rows: Row[] }>;

  /** The rows that ClinVar puts into another group than the table's own classification. */
  differences(): Promise<Difference[]>;

  summary(): Promise<Summary>;

  /**
   * Read `text` for a row in place of its cells. A gene or a transcript in it goes before those of
   * the row. Then `agree(row)` and `nextLookup({ row })` ask for it. The person's cells stay. Without
   * a text, the row is read as the table has it again. That also ends the wait of a `nextLookup` for
   * the row. Rejects with `no_row`.
   */
  correct(row: number, text?: string): Promise<Row>;

  /**
   * The finished file: the person's own, with our columns behind the table. It can be saved at any
   * time. Every row about which not everything was asked says so, and so does a last row below the
   * table. `as` gives an Excel file as text. Rejects with `no_room` if our columns don't fit into
   * the sheet, and with `nothing_to_ask` if `Plan.fault` is there.
   */
  save(options?: { as?: "csv" | "tsv" }): Promise<Saved>;

  /** The person has the file that `save` made last, as far as the page can tell. */
  takeFile(): Promise<void>;

  /** What a person wrote with `correct`, on all sheets. */
  written(): Promise<Written>;

  /** Stop the worker and free its memory. Every open call rejects with `closed`. */
  close(): void;
}

export interface Sheet {
  name: string;
  isHidden: boolean;
  isTaken: boolean;
  /** How many cells hold a DNA change or place, or protein changes, star names or rs numbers if it has none. A hidden sheet is read only when a person takes it. */
  changes?: number;
}

/** Whatever is left out is read from the table. */
export interface Choices {
  /** The name of a sheet, or its number from 1. */
  sheet?: string | number;
  /** For each table of the sheet, in their order. Null for one without a choice. */
  tables?: (TableChoice | null)[];
}

export interface TableChoice {
  /** Each by its heading, its number from 1, or its letter as in Excel. A number that is no string
   *  is its place, and no heading is taken for it. */
  columns?: Partial<Record<ColumnUse, string | number>>;
  /** The row of the headings in the file. */
  headerRow?: number;
  /** A gene or a transcript with its version, for the rows that name none. */
  on?: string;
  assembly?: Assembly;
}

export type ColumnUse = "gene" | "transcript" | "dna" | "protein" | "class";

export interface Plan {
  sheets: Sheet[];
  tables: PlannedTable[];
  /** Rows with a variant that the file hides. They are looked up too. */
  hiddenRows: number;
  toSend: ToSend;
  /** Why nothing can be looked up. */
  fault?: { code: "nothing_to_ask"; message: string; missing?: Missing };
  /** Why the Excel file can't take our columns. Save it as text then. */
  noRoom?: { code: "no_room"; message: string };
}

/** What a person has to choose: `on` or the column for `gene`, a column for `changes`. */
export type Missing = "gene" | "changes" | "assembly";

export interface PlannedTable {
  from: number;
  to: number;
  headerRow: number;
  assembly: string;
  columns: (Column & { use: ColumnUse | "rs" | "star" | "place" | "build" | "checked"; /** False for the classification and for what is "checked", which are only compared. "build" names the genome build, which goes with each question. */ isSent: boolean })[];
  /** Columns that nothing is sent from. */
  notSent: Column[];
  /** Those of them that hold variants too. DNA changes aren't looked up. Protein changes and places
   *  in the genome are compared as far as they can be, and a row says it if they can't be the same
   *  change. The remarks of the finished table say what came of a column. What holds "not_compared"
   *  is neither looked up nor compared, so tell the person. */
  leftOut: (Column & { holds: "dna" | "protein" | "place" | "not_compared" })[];
  /** The first rows below the headings. */
  rows: string[][];
  missing?: Missing;
  /** Why this table can't be looked up, and what helps. The others can. */
  message?: string;
}

export interface Column {
  heading: string;
  /** Its letters in an Excel file, and its number in a text. */
  column: string;
  number: number;
}

/** What goes out first, if the lookup starts now. A text that has an answer isn't in it. */
export interface ToSend {
  texts: number;
  /** Different genes and transcripts in these texts. */
  genes: number;
  transcripts: number;
  /** Texts with a change on a transcript or of a protein, and texts with a place on a chromosome. */
  changes: number;
  places: number;
  /** Texts with a star name such as CYP2C9*3. */
  starNames: number;
  /** Different rs numbers in these texts, alone or beside a change. */
  numbers: number;
  /** What can follow. It depends on the answers. */
  later: {
    /** The most texts that can follow. */
    atMost: number;
    /** Places to ask gnomAD about. */
    frequencies: number;
    /** Places to ask for on the other genome build. */
    otherBuild: number;
  };
}

export interface Question {
  /** Nothing at all is left to ask. */
  isDone: boolean;
  /** How many variants go out first. Those that the service failed on go again. */
  texts: number;
  /** What goes out, and what can follow. Empty if nothing does. */
  says: string[];
  /** A name in the first sentence that goes out, as an example. */
  suchAs?: string;
  /** In the order of `Plan.tables`. */
  tables: {
    /** What each column is called, by its number. If others have its heading, it says which one it is. */
    called: Record<number, string>;
    /** Columns, and what is so about them, such as that they stay. */
    stays: [columns: string, what: string][];
  }[];
}

/** What a person wrote. */
export interface Written {
  corrections: {
    /** The name of its sheet. A text has none. */
    sheet?: string;
    row: number;
    text: string;
    /** Whether a file that is saved now has it. If not, another sheet is read, or the choices leave the row out. */
    isSaved: boolean;
  }[];
  /** What a file that is saved now has of it and what it hasn't, to tell a person. Empty if it has everything. */
  says: string[];
  /** Whether something of it is in no file that they took, or was taken back since. */
  isUnsaved: boolean;
}

export interface Lookup {
  method: "GET" | "POST";
  /** To put behind the address of the service. */
  path: string;
  /** JSON, for a POST. */
  body?: string;
  /** How many texts are in it. */
  texts: number;
  /** Hand over any reply of the service, also one that says no. */
  reply(status: number, body: string, retryAfter?: string | null): Promise<void>;
  /** No reply came. */
  failed(message?: unknown): Promise<void>;
  /** The person stopped it. Its texts are still open, and nothing waits. */
  stop(): Promise<void>;
}

export interface Progress {
  /** Texts of the table with an answer, and all of them. */
  answered: number;
  all: number;
  /** What is looked up now. The later ones follow from the answers. */
  stage?: "service" | "names" | "frequencies" | "other_build";
  /** How many texts of this stage are left. */
  left: number;
  /** The same to tell a person, once the names are read. */
  says?: string;
  /** Why nothing is sent at the moment, and when it goes on, as `Date.now()` counts. */
  waiting?: { message: string; again: number };
  isDone: boolean;
}

export type Status = "ok" | "check" | "not_read" | "no_variant";

/** The code of a reason. A newer package can have more. */
export type Reason =
  | "no_gene" | "default_transcript" | "other_transcript" | "gene_column" | "columns" | "above_headings" | "build"
  | "no_transcript" | "unknown_gene" | "other_gene" | "no_change" | "hidden_sign" | "raised_text" | "unread_word"
  | "other_column" | "swapped" | "from_above" | "not_compared" | "other_place" | "only_protein" | "no_chromosome" | "wrong_bases"
  | "refused" | "another_name" | "qualification" | "no_own_record" | "other_bases" | "other_protein" | "old_numbers"
  | "service_failed" | "newer_service" | "not_asked" | "corrected";

/** The field of `TableChoice` that helps. */
export type SettledBy = "on" | "assembly" | "columns" | "headerRow";

export interface ReasonGroup {
  reason: Reason;
  count: number;
  /** One choice for a whole table can settle it for all of its rows. */
  settledBy?: SettledBy;
  tables: { table: number; count: number }[];
  /** The first two rows, each with its own sentence. */
  examples: { row: number; names: string[]; text: string }[];
}

export interface Which {
  status?: Status;
  /** Rows that are doubtful or not read because of it. */
  reason?: Reason;
  table?: number;
  row?: number;
  /** How many to leave out, and how many to give. 0 and 50 if left out. */
  from?: number;
  count?: number;
}

export interface Row {
  row: number;
  table: number;
  status: Status;
  /** All sentences, as in the finished file. */
  note: string;
  notes: { reason: Reason; text: string; /** Whether it speaks against the answer. */ isDoubt: boolean }[];
  /** What was read from the row, as it is sent. */
  names: string[];
  /** The person's own cells. */
  own: string[];
  /** Our cells by their headings, such as `hgvs_c`. A row without a variant has none. */
  ours: Record<string, string>;
  /** Something about it wasn't asked yet. */
  isOpen: boolean;
  /** The text that a person wrote for it. */
  corrected?: string;
}

export interface Difference {
  row: number;
  table: number;
  names: string[];
  /** The table's word and ClinVar's. */
  own: string;
  clinvar: string;
  stars: string;
}

export interface Summary {
  rows: number;
  ok: number;
  check: number;
  notRead: number;
  noVariant: number;
  /** Rows that ClinVar puts into another group. */
  differ: number;
  /** Rows about which not everything was asked. */
  open: number;
  /** Changes that the service failed on. `retry` asks for them again. */
  failed: number;
  /** Sentences about a whole table. A warning has to be shown. */
  remarks: { table: number; text: string; isWarning: boolean; settledBy?: SettledBy; value?: string }[];
}

export interface Saved {
  bytes: Uint8Array;
  /** How the name of an Excel file or of its text ends. A text keeps the ending that it had. */
  ending?: "xlsx" | "xlsm" | "xltx" | "xltm" | "csv" | "tsv";
  /** Rows of the table, counted again in the finished file. The two are always the same. */
  rowsIn: number;
  rowsOut: number;
  /** Rows about which not everything was asked. */
  open: number;
  /** The numbers in one sentence. */
  summary: string;
}

/** Rejections have a `code` for the page and a `message` for the person. */
export class TableError extends Error {
  code:
    | "not_a_table" | "no_sheet" | "bad_choice" | "not_planned" | "nothing_to_ask" | "not_agreed" | "service_failed" | "no_row"
    | "no_room" | "not_saved" | "replaced" | "closed" | "load_failed" | "out_of_memory" | "io_error";
  /** With `nothing_to_ask`. */
  missing?: Missing;
}
