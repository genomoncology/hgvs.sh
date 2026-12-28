import { setImmediate, setTimeout } from "node:timers/promises";
import { fileClient, native, readOptions, subscribeAbort, validateSignal } from "./client.js";
import { makeError, UsageError } from "./errors.js";
import type { CallOptions, HgvsClient, TranscriptsMode } from "./types.js";
import type {
  Choices, Counts, DiagramData, Difference, Note, OneReason, OneRow, Plan, Saved, Summary,
  Unreadables, VcfColumn, VcfProgress, VcfRecord, VcfRow,
} from "./file_types.js";

export interface FileOptions extends CallOptions {
  client?: HgvsClient;
  /** Set false to forbid all requests. */
  lookup?: boolean;
  assembly?: string;
}
export interface VcfOptions extends FileOptions {
  sample?: string;
  ped?: string;
  roles?: {
    child?: string; father?: string; mother?: string; sex?: "male" | "female";
    tumor?: string; normal?: string; overrule?: boolean;
  };
  transcripts?: TranscriptsMode | string[];
}
export interface StreamOptions extends FileOptions {
  filter?: string;
}
export interface TableOptions extends FileOptions {
  sheet?: number | string;
  on?: string;
  headerRow?: number;
  geneColumn?: string;
  transcriptColumn?: string;
  dnaColumn?: string;
  proteinColumn?: string;
  classColumn?: string;
}
export interface FilterOptions extends CallOptions { filter?: string }
export interface RowOptions extends FilterOptions { columns?: readonly VcfColumn[]; order?: string }
export interface Within extends CallOptions { within?: string }
export interface BarOptions extends Within { who?: "child" | "tumor" }
export type Circles = Extract<DiagramData, { whole: unknown }>;
export type Bars = Extract<DiagramData, { bars: unknown }>;

function options(o: FileOptions, ...extra: string[]) {
  readOptions(o, ["lookup", "client", "signal", "assembly", ...extra]);
  if (o.lookup !== undefined && typeof o.lookup !== "boolean") throw new TypeError("lookup must be a boolean");
  return o.lookup === false ? undefined : fileClient(o.client);
}

function safe(n: number) {
  if (!Number.isSafeInteger(n)) throw new RangeError("File integer outside the safe JavaScript range.");
  return n;
}

function append(list: unknown[], page: unknown[] | Record<string, unknown[]>) {
  if (Array.isArray(page)) {
    list.push(...page);
    return;
  }
  // Indexed VCF rows arrive by column, with nulls and their reasons intact.
  const fields = Object.entries(page);
  const n = fields[0]?.[1].length ?? 0;
  for (let i = 0; i < n; i++) {
    const row: Record<string, unknown> = {};
    for (const [name, values] of fields) row[name] = values[i];
    list.push(row);
  }
}

const unsaved = new Set<object>();
function warn(key: object) {
  if (!unsaved.delete(key)) return;
  try { process.emitWarning("Closing a VCF with unsaved notes.", "ResourceWarning"); }
  catch { /* A warning must never replace the caller's exception. */ }
}
const forgotten = new FinalizationRegistry(warn);
process.on("exit", () => {
  for (const _ of unsaved) process.stderr.write("ResourceWarning: Closing a VCF with unsaved notes.\n");
});

type Request = <T>(operation: string, args?: unknown, client?: ReturnType<typeof fileClient>, transcripts?: unknown) => Promise<T>;

abstract class Reader {
  #file = native.fileHandle();
  #busy = false;
  #closed = false;
  #key = {};

  // Enumerable so structured clone and IPC both reject an open handle.
  readonly toJSON = () => { throw new TypeError("Cannot copy a file handle. Open a separate reader."); };

  protected async run<T>(signal: AbortSignal | undefined, work: (ask: Request) => Promise<T>): Promise<T> {
    if (this.#closed) throw new UsageError("usage", "The file is closed.");
    if (this.#busy) throw new UsageError("usage", "The file is busy. Await the previous call.");
    validateSignal(signal)?.throwIfAborted();
    this.#busy = true;
    let off: (() => void) | undefined;
    let skipped = false;
    try {
      return await work(async (operation, args = null, client, transcripts) => {
        if (signal && !off) {
          // A cancellation in the submitting turn can prevent dispatch entirely.
          await setImmediate();
          signal.throwIfAborted();
          off = subscribeAbort(signal, () => { skipped = !!this.#file("cancel"); });
        }
        const writes = ["correct", "restore", "setNote", "save"].includes(operation);
        this.#file(operation, JSON.stringify(args), client, transcripts);
        let list: unknown[] | undefined;
        let value: string | undefined;
        for (let turn = 0; value === undefined; turn++) {
          // Yield on every page, and back off while waiting for disk or HTTP.
          await (turn < 4 ? setImmediate() : setTimeout(1));
          // For a started write only Rust knows whether the edit committed.
          if (!writes || skipped) signal?.throwIfAborted();
          value = this.#file();
          if (value?.startsWith("+")) {
            append(list ??= [], JSON.parse(value.slice(1)));
            value = undefined;
            turn = -1;
          }
        }
        if (value.startsWith("!")) {
          signal?.throwIfAborted();
          const payload = JSON.parse(value.slice(1));
          throw makeError({ ...payload, firstUnfinished: payload.firstUnfinished ?? undefined });
        }
        const result = JSON.parse(value);
        if (list && operation === "plan") result.toSend.names = list;
        else if (list) return list;
        return result;
      });
    } finally {
      this.#file("release");
      off?.();
      this.#busy = false;
    }
  }

  protected call<T>(op: string, args?: unknown, o?: CallOptions): Promise<T> {
    return this.run(o?.signal, ask => ask<T>(op, args));
  }

  protected async edit(op: string, args: unknown, o?: CallOptions): Promise<void> {
    const count = await this.call<number>(op, args, o);
    forgotten.unregister(this.#key);
    if (count) {
      unsaved.add(this.#key);
      forgotten.register(this, this.#key, this.#key);
    } else unsaved.delete(this.#key);
  }

  async close(): Promise<void> {
    if (this.#closed) return;
    await this.call("close");
    this.#closed = true;
    forgotten.unregister(this.#key);
    if (unsaved.has(this.#key)) {
      warn(this.#key);
      // Node emits warnings on the next tick. Deliver before the caller can exit.
      await setImmediate();
    }
  }
  [Symbol.asyncDispose]() { return this.close(); }
}

class Index extends Reader {
  async open(path: string, o: VcfOptions) {
    const client = options(o, "sample", "ped", "roles", "transcripts");
    const { sample, ped, roles, assembly } = o;
    await this.run(o.signal, ask => ask("openVcf", [path, sample, ped, roles, assembly], client, o.transcripts));
    return this;
  }
  count(o: FilterOptions = {}) { return this.call<number>("count", o.filter, o); }
  rows(o: RowOptions = {}): Promise<VcfRecord[]> {
    const { filter, columns, order } = o;
    return this.call("rows", [filter, columns, order], o);
  }
  choices(field: string, o?: CallOptions) { return this.call<Choices>("choices", field, o); }
  familyCounts(o: Within = {}) { return this.call<Circles>("diagram", ["family", o.within, null], o); }
  tumorNormalCounts(o: Within = {}) { return this.call<Circles>("diagram", ["tumor_normal", o.within, null], o); }
  shareBars(o: BarOptions = {}) { return this.call<Bars>("diagram", ["shares", o.within, o.who], o); }
  effectBars(o: BarOptions = {}) { return this.call<Bars>("diagram", ["effects", o.within, o.who], o); }
  unreadable(o?: CallOptions) { return this.call<Unreadables>("unreadable", null, o); }
  progress(o?: CallOptions) { return this.call<VcfProgress>("progress", null, o); }
  notes(o?: CallOptions) { return this.call<Note[]>("notes", null, o); }
  noteCounts(o?: CallOptions) { return this.call<Counts>("noteCounts", null, o); }
  async setNote(row: number, alt: string, note: string, o?: CallOptions) { await this.edit("setNote", [safe(row), alt, note], o); }
  save(path: string, o?: CallOptions) { return this.edit("save", path, o); }
}

export type Vcf = Omit<Index, "open" | "toJSON">;
export async function openVcf(path: string, o: VcfOptions = {}): Promise<Vcf> {
  return new Index().open(path, o);
}

class Sheet extends Reader {
  async open(path: string, o: TableOptions) {
    const client = options(o, "sheet", "on", "headerRow", "geneColumn", "transcriptColumn", "dnaColumn", "proteinColumn", "classColumn");
    const { signal, sheet, assembly, on, headerRow, geneColumn, transcriptColumn, dnaColumn, proteinColumn, classColumn } = o;
    if (headerRow !== undefined) safe(headerRow);
    if (typeof sheet === "number") safe(sheet);
    await this.run(signal, ask => ask("openTable",
      [path, sheet?.toString(), assembly, on, headerRow, geneColumn, transcriptColumn, dnaColumn, proteinColumn, classColumn], client));
    return this;
  }
  plan(o?: CallOptions) { return this.call<Plan>("plan", null, o); }
  async annotate(o?: CallOptions) { await this.call("annotate", null, o); }
  rows(o?: CallOptions) { return this.call<OneRow[]>("rows", null, o); }
  async correct(row: number, text: string, o?: CallOptions) { return this.call<OneRow>("correct", [safe(row), text], o); }
  async restore(row: number, o?: CallOptions) { return this.call<OneRow>("restore", safe(row), o); }
  reasons(o?: CallOptions) { return this.call<OneReason[]>("reasons", null, o); }
  differences(o?: CallOptions) { return this.call<Difference[]>("differences", null, o); }
  summary(o?: CallOptions) { return this.call<Summary>("summary", null, o); }
  save(path: string, o?: CallOptions) { return this.call<Saved>("save", path, o); }
}

export type Table = Omit<Sheet, "open" | "toJSON">;
export async function openTable(path: string, o: TableOptions = {}): Promise<Table> {
  return new Sheet().open(path, o);
}

export interface StreamSummary extends Record<string, unknown> {
  rows_read: number;
  alleles_looked_up: number;
  alleles_not_looked_up: number;
  alleles_refused: number;
}

class Stream extends Reader implements AsyncIterableIterator<VcfRow, undefined> {
  #open?: (ask: Request) => Promise<void>;
  #batch: VcfRow[] = [];
  #at = 0;
  #stop = new AbortController();
  #signal: AbortSignal;
  #pending?: Promise<IteratorResult<VcfRow, undefined>>;

  constructor(path: string, o: StreamOptions) {
    super();
    const client = options(o, "filter");
    const { filter, assembly, signal } = o;
    this.#open = ask => ask("streamVcf", [path, filter, assembly], client);
    this.#signal = signal ? AbortSignal.any([signal, this.#stop.signal]) : this.#stop.signal;
  }

  #claimed = false;
  [Symbol.asyncIterator]() {
    if (this.#claimed) throw new UsageError("usage", "This stream already has a reader.");
    this.#claimed = true;
    return this;
  }

  async next(): Promise<IteratorResult<VcfRow, undefined>> {
    if (this.#pending) throw new UsageError("usage", "Await the previous next() call.");
    this.#pending = this.run(this.#signal, async ask => {
      if (this.#open) {
        await this.#open(ask);
        this.#open = undefined;
      }
      if (this.#at === this.#batch.length) {
        this.#batch = await ask<VcfRow[]>("next");
        this.#at = 0;
      }
      const row = this.#batch[this.#at];
      if (!row) return { done: true, value: undefined };
      this.#at++;
      return { done: false, value: row };
    });
    try {
      const item = await this.#pending;
      if (item.done) await this.close();
      return item;
    } catch (e) {
      await this.close();
      throw e;
    } finally {
      this.#pending = undefined;
    }
  }

  async return(): Promise<IteratorResult<VcfRow, undefined>> {
    this.#stop.abort();
    await this.#pending?.catch(() => {});
    await this.close();
    return { done: true, value: undefined };
  }

  async save(path: string, o?: CallOptions): Promise<StreamSummary> {
    if (this.#pending) throw new UsageError("usage", "Await the previous next() call.");
    try {
      return await this.run(o?.signal ? AbortSignal.any([this.#signal, o.signal]) : this.#signal, async ask => {
        if (this.#open) {
          await this.#open(ask);
          this.#open = undefined;
        }
        return ask<StreamSummary>("save", path);
      });
    } finally {
      await this.close();
    }
  }
}

export type VcfStream = Omit<Stream, "toJSON">;
export function streamVcf(path: string, o: StreamOptions = {}): VcfStream {
  return new Stream(path, o);
}
