import { createRequire } from "node:module";
import { ConfigError, HgvsError, makeError, type NativeErrorPayload } from "./errors.js";
import { readGene, readVariants } from "./gene.js";
import type {
  AnnotateOptions,
  AnnotationResult,
  CallOptions,
  ClientOptions,
  ClinVar,
  ClinVarClassification,
  ClinVarCombination,
  ClinVarStatement,
  CToGOptions,
  CToGResult,
  CToPOptions,
  Gene,
  GeneCount,
  GeneOptions,
  GeneVariant,
  GToCOptions,
  GToCResult,
  HgvsClient,
  ItemError,
  NormalizeOptions,
  NormalizeResult,
  ParseResult,
  ProteinProjectionResult,
  SearchOptions,
  SearchResult,
  ServiceInfo,
  SummaryLine,
  TranscriptsMode,
  TranscriptsOptions,
  ValidateOptions,
  ValidationResult,
} from "./types.js";

type NativeEnvelope<T> = { ok: true; value: T } | { ok: false; error: NativeErrorPayload };

interface NativeClientHandle {
  readonly __brand: "NativeClient";
}

interface NativeCallControl {
  readonly __brand: "CallControl";
}

interface NativeGeneVariants {
  readonly __brand: "NativeGeneVariants";
}

/** The service's own JSON, and any fields that this version doesn't know. Without `json`, there is nothing more. */
interface NativeJson {
  json?: string;
  unknown?: string;
}

interface NativeStartedCall<T> {
  promise: Promise<NativeEnvelope<T> | undefined>;
  control: NativeCallControl;
}

interface NativeClientOptions {
  url?: string;
  allowInsecureHttp?: boolean;
  config?: string;
  profile?: string;
  assembly?: string;
  fields?: string[];
  batchSize?: number;
  parallel?: number;
  maxRetries?: number;
  timeoutMs?: number;
  apiKey?: string;
}

interface NativeFile {
  (): string | undefined;
  (operation: "cancel"): boolean | undefined;
  (operation: "release"): void;
  (operation: string, args: string, client: NativeClientHandle | undefined, transcripts: unknown): void;
}

interface NativeBinding {
  fileHandle(): NativeFile;
  classificationSummary(entry: string): string;
  clinvarElsewhere(clinvar: string): string | undefined;
  createClient(
    options: NativeClientOptions,
  ): NativeEnvelope<{ client: NativeClientHandle }>;
  batchWindow(client: NativeClientHandle): number;
  closeClient(client: NativeClientHandle): void;
  finishCall(control: NativeCallControl): void;
  cancelCall(control: NativeCallControl): void;
  startInfo(client: NativeClientHandle): NativeEnvelope<NativeStartedCall<ServiceInfo>>;
  startParse(
    client: NativeClientHandle,
    variant: string,
  ): NativeEnvelope<NativeStartedCall<ParseResult>>;
  startParseBatch(
    client: NativeClientHandle,
    variants: string[],
  ): NativeEnvelope<NativeStartedCall<Array<ParseResult | ItemError>>>;
  startValidate(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
    checkRef: boolean,
  ): NativeEnvelope<NativeStartedCall<ValidationResult>>;
  startValidateBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
    checkRef: boolean,
  ): NativeEnvelope<NativeStartedCall<Array<ValidationResult | ItemError>>>;
  startNormalize(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
    shift: string,
  ): NativeEnvelope<NativeStartedCall<NormalizeResult>>;
  startNormalizeBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
    shift: string,
  ): NativeEnvelope<NativeStartedCall<Array<NormalizeResult | ItemError>>>;
  startSearch(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<SearchResult>>;
  startSearchBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<Array<SearchResult | ItemError>>>;
  startGene(
    client: NativeClientHandle,
    gene: string,
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<NativeJson>>;
  startGeneVariants(
    client: NativeClientHandle,
    gene: string,
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<NativeJson>> & { pages: NativeGeneVariants };
  startGenePage(pages: NativeGeneVariants): NativeEnvelope<NativeStartedCall<NativeJson>>;
  closeGeneVariants(pages: NativeGeneVariants): void;
  startTranscripts(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<AnnotationResult>>;
  startTranscriptsBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
  ): NativeEnvelope<NativeStartedCall<Array<AnnotationResult | ItemError>>>;
  startGToC(
    client: NativeClientHandle,
    variant: string,
    transcript: string | undefined,
    assembly: string | undefined,
    normalize: boolean,
  ): NativeEnvelope<NativeStartedCall<GToCResult>>;
  startGToCBatch(
    client: NativeClientHandle,
    variants: string[],
    transcript: string | undefined,
    assembly: string | undefined,
    normalize: boolean,
  ): NativeEnvelope<NativeStartedCall<Array<GToCResult | ItemError>>>;
  startCToG(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
    inPar: string | undefined,
    normalize: boolean,
  ): NativeEnvelope<NativeStartedCall<CToGResult>>;
  startCToGBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
    inPar: string | undefined,
    normalize: boolean,
  ): NativeEnvelope<NativeStartedCall<Array<CToGResult | ItemError>>>;
  startCToP(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
    threeLetter: boolean,
    predicted: boolean,
  ): NativeEnvelope<NativeStartedCall<ProteinProjectionResult>>;
  startCToPBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
    threeLetter: boolean,
    predicted: boolean,
  ): NativeEnvelope<NativeStartedCall<Array<ProteinProjectionResult | ItemError>>>;
  startAnnotate(
    client: NativeClientHandle,
    variant: string,
    assembly: string | undefined,
    transcripts: string | string[] | undefined,
    fields: string[] | undefined,
  ): NativeEnvelope<NativeStartedCall<AnnotationResult>>;
  startOpenLine(
    client: NativeClientHandle,
    variant: string,
    assembly: string,
    fields: string[] | undefined,
    transcripts: string | undefined,
    address: string | undefined,
  ): NativeEnvelope<NativeStartedCall<NativeJson & { variant?: AnnotationResult }>>;
  startAnnotateBatch(
    client: NativeClientHandle,
    variants: string[],
    assembly: string | undefined,
    transcripts: string | string[] | undefined,
    fields: string[] | undefined,
  ): NativeEnvelope<NativeStartedCall<Array<AnnotationResult | ItemError>>>;
}

const require = createRequire(import.meta.url);

/** The package has one compiled file for each system that it runs on. */
function loadNative(): NativeBinding {
  const system = `${process.platform}-${process.arch}`;
  try {
    return require(`../native/${system}.node`) as NativeBinding;
  } catch (cause) {
    throw new Error(
      `hgvs-sh doesn't support this system (${system}). Use macOS 11 or later, or Linux with glibc 2.28 or later, on x64 or arm64, or Windows on x64. Use Debian instead of Alpine.`,
      { cause },
    );
  }
}

export const native = loadNative();

const ENV_KEYS = [
  "HGVS_URL",
  "HGVS_CONFIG",
  "HGVS_PROFILE",
  "HGVS_ASSEMBLY",
  "HGVS_FIELDS",
  "HGVS_ALLOW_INSECURE_HTTP", "HGVS_BATCH_SIZE", "HGVS_PARALLEL",
  "HGVS_MAX_RETRIES",
  "HGVS_TIMEOUT_MS",
  "HGVS_API_KEY",
  "XDG_CONFIG_HOME",
  "HOME",
  ...(process.platform === "win32" ? ["APPDATA"] : []),
] as const;

function envSnapshot(): string {
  return JSON.stringify(ENV_KEYS.map((key) => process.env[key] ?? null));
}

// Positions count from 1, like `firstUnfinished`.
function stringEntry(value: unknown, position: number, name: string): string {
  if (typeof value !== "string") {
    const got = value === null ? "null" : typeof value;
    throw new TypeError(
      `Entry ${position} of ${name} (counting from 1) must be a string, not ${got}.`,
    );
  }
  return value;
}

function stringEntries(values: Iterable<string>, name: string): string[] {
  const out: string[] = [];
  for (const value of values) {
    out.push(stringEntry(value, out.length + 1, name));
  }
  return out;
}

function asStringList(value: Iterable<string> | undefined, name: string): string[] | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (typeof value === "string") {
    throw new ConfigError("invalid_config", `${name} must be an iterable of strings, not a string.`);
  }
  return stringEntries(value, name);
}

function asTranscripts(
  value: TranscriptsMode | Iterable<string> | undefined,
): string | string[] | undefined {
  if (value === undefined || typeof value === "string") {
    return value;
  }
  return stringEntries(value, "transcripts");
}

function asGene(value: string): string {
  if (typeof value !== "string") {
    throw new TypeError("gene must be a string");
  }
  return value;
}

const MAX_U32 = 4294967295;
/** Longest that a stream's first item waits for others to share its request. */
const LONGEST_WAIT_MS = 250;

function validateBatchSize(value: number | undefined, name = "batchSize"): number | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
    throw new ConfigError(
      "invalid_config",
      `${name} must be a positive whole number (1 or greater).`,
    );
  }
  return value;
}

function validateMaxRetries(value: number | undefined): number | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0 || value > MAX_U32) {
    throw new ConfigError(
      "invalid_config",
      "maxRetries must be a whole number from 0 to 4294967295.",
    );
  }
  return value;
}

function validateTimeoutMs(value: number | undefined): number | undefined {
  if (value === undefined) {
    return undefined;
  }
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1 || value > MAX_U32) {
    throw new ConfigError(
      "invalid_config",
      "timeoutMs must be a whole number of milliseconds from 1 to 4294967295.",
    );
  }
  return value;
}

const clientOptions = ["url", "config", "profile", "assembly", "fields", "batchSize", "parallel", "maxRetries", "timeoutMs", "apiKey", "allowInsecureHttp"];
const annotateOptions = ["assembly", "transcripts", "fields", "signal"];

export function readOptions<T extends object>(options: T | undefined, allowed: string[]): T | undefined {
  if (options === undefined) {
    return undefined;
  }
  if (typeof options !== "object" || options === null) {
    throw new TypeError("options must be an object");
  }
  for (const key of Object.keys(options)) {
    if (!allowed.includes(key)) {
      const choices = allowed.length === 1
        ? allowed[0]
        : `${allowed.slice(0, -1).join(", ")} or ${allowed.at(-1)}`;
      throw new TypeError(`Unknown option '${key}'. Use ${choices}.`);
    }
  }
  return options;
}

export function validateSignal(signal: AbortSignal | undefined): AbortSignal | undefined {
  if (signal === undefined) {
    return undefined;
  }
  if (
    typeof signal !== "object" ||
    signal === null ||
    typeof signal.aborted !== "boolean" ||
    typeof signal.addEventListener !== "function" ||
    typeof signal.removeEventListener !== "function"
  ) {
    throw new TypeError("signal must be an AbortSignal");
  }
  return signal;
}

const signalListeners = new WeakMap<
  AbortSignal,
  { handlers: Set<() => void>; onAbort: () => void }
>();

export function subscribeAbort(signal: AbortSignal, handler: () => void): () => void {
  let entry = signalListeners.get(signal);
  if (!entry) {
    const handlers = new Set<() => void>();
    const onAbort = (): void => {
      signalListeners.delete(signal);
      for (const fn of [...handlers]) {
        fn();
      }
      handlers.clear();
    };
    entry = { handlers, onAbort };
    signalListeners.set(signal, entry);
    signal.addEventListener("abort", onAbort, { once: true });
  }
  entry.handlers.add(handler);
  return () => {
    const current = signalListeners.get(signal);
    if (!current) {
      return;
    }
    current.handlers.delete(handler);
    if (current.handlers.size === 0) {
      signalListeners.delete(signal);
      signal.removeEventListener("abort", current.onAbort);
    }
  };
}

type NextOutcome<T> =
  | { kind: "step"; result: IteratorResult<T> }
  | { kind: "inputError"; error: unknown }
  | { kind: "aborted"; reason: unknown };

function nextWithSignal<T>(
  iterator: AsyncIterator<T> | Iterator<T>,
  signal: AbortSignal | undefined,
): Promise<NextOutcome<T>> {
  if (signal?.aborted) {
    return Promise.resolve({ kind: "aborted", reason: signal.reason });
  }
  let nextPromise: Promise<IteratorResult<T>>;
  try {
    nextPromise = Promise.resolve(iterator.next());
  } catch (error) {
    return Promise.resolve({ kind: "inputError", error });
  }
  if (!signal) {
    return nextPromise.then(
      (result) => ({ kind: "step", result }),
      (error) => ({ kind: "inputError", error }),
    );
  }
  return new Promise<NextOutcome<T>>((resolve) => {
    let settled = false;
    const unsubscribe = subscribeAbort(signal, () => {
      if (settled) {
        return;
      }
      settled = true;
      resolve({ kind: "aborted", reason: signal.reason });
    });
    nextPromise.then(
      (result) => {
        unsubscribe();
        if (settled) {
          return;
        }
        settled = true;
        resolve({ kind: "step", result });
      },
      (error) => {
        unsubscribe();
        if (settled) {
          return;
        }
        settled = true;
        resolve({ kind: "inputError", error });
      },
    );
  });
}

class ClientImpl implements HgvsClient {
  private readonly handle: NativeClientHandle;
  private closed = false;

  constructor(options: ClientOptions = {}) {
    readOptions(options, clientOptions);
    const nativeOpts: NativeClientOptions = {};
    if (options.url !== undefined) nativeOpts.url = options.url;
    if (options.config !== undefined) nativeOpts.config = options.config;
    if (options.profile !== undefined) nativeOpts.profile = options.profile;
    if (options.assembly !== undefined) nativeOpts.assembly = options.assembly;
    const fields = asStringList(options.fields, "fields");
    if (fields !== undefined) nativeOpts.fields = fields;
    if (options.parallel !== undefined) nativeOpts.parallel = validateBatchSize(options.parallel, "parallel")!;
    const batchSize = validateBatchSize(options.batchSize);
    if (batchSize !== undefined) nativeOpts.batchSize = batchSize;
    const maxRetries = validateMaxRetries(options.maxRetries);
    if (maxRetries !== undefined) nativeOpts.maxRetries = maxRetries;
    const timeoutMs = validateTimeoutMs(options.timeoutMs);
    if (timeoutMs !== undefined) nativeOpts.timeoutMs = timeoutMs;
    if (options.apiKey !== undefined) nativeOpts.apiKey = options.apiKey;
    const { allowInsecureHttp } = options;
    if (allowInsecureHttp !== undefined) {
      if (typeof allowInsecureHttp !== "boolean") {
        throw new ConfigError("invalid_config", "allowInsecureHttp must be true or false.");
      }
      nativeOpts.allowInsecureHttp = allowInsecureHttp;
    }

    const created = native.createClient(nativeOpts);
    if (!created.ok) {
      throw makeError(created.error);
    }
    this.handle = created.value.client;
  }

  close(): void {
    if (!this.closed) {
      this.closed = true;
      native.closeClient(this.handle);
    }
  }

  ensureOpen(): NativeClientHandle {
    if (this.closed) {
      throw new ConfigError("client_closed", "Client has been closed.");
    }
    return this.handle;
  }

  private safePromise<T>(fn: () => Promise<T>): Promise<T> {
    try {
      return fn();
    } catch (err) {
      return Promise.reject(err);
    }
  }

  private run<T>(
    start: (handle: NativeClientHandle) => NativeEnvelope<NativeStartedCall<T>>,
    signal: AbortSignal | undefined,
  ): Promise<T> {
    let validatedSignal: AbortSignal | undefined;
    let started: NativeEnvelope<NativeStartedCall<T>>;
    try {
      validatedSignal = validateSignal(signal);
      if (validatedSignal?.aborted) {
        return Promise.reject(validatedSignal.reason);
      }
      const handle = this.ensureOpen();
      started = start(handle);
    } catch (err) {
      return Promise.reject(err);
    }
    if (!started.ok) {
      return Promise.reject(makeError(started.error));
    }
    const { promise, control } = started.value;
    return new Promise<T>((resolve, reject) => {
      let settled = false;
      let unsubscribe: (() => void) | undefined;
      const onAbort = (): void => {
        if (settled) {
          return;
        }
        settled = true;
        native.cancelCall(control);
        native.finishCall(control);
        reject(validatedSignal!.reason);
      };
      if (validatedSignal) {
        if (validatedSignal.aborted) {
          onAbort();
          return;
        }
        unsubscribe = subscribeAbort(validatedSignal, onAbort);
      }
      promise.then(
        (env) => {
          unsubscribe?.();
          if (settled) {
            return;
          }
          settled = true;
          native.finishCall(control);
          if (!env) {
            reject(
              makeError({
                code: "connection_error",
                message: "Request ended unexpectedly.",
              }),
            );
            return;
          }
          if (env.ok) {
            resolve(env.value);
          } else {
            reject(makeError(env.error));
          }
        },
        (err) => {
          unsubscribe?.();
          if (settled) {
            return;
          }
          settled = true;
          native.finishCall(control);
          reject(err);
        },
      );
    });
  }

  info(options?: CallOptions): Promise<ServiceInfo> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["signal"]);
      const signal = validateSignal(opts?.signal);
      return this.run((h) => native.startInfo(h), signal);
    });
  }

  parse(variant: string, options?: CallOptions): Promise<ParseResult>;
  parse(
    variants: Iterable<string>,
    options?: CallOptions,
  ): Promise<Array<ParseResult | ItemError>>;
  parse(
    variant: string | Iterable<string>,
    options?: CallOptions,
  ): Promise<ParseResult | Array<ParseResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["signal"]);
      const signal = validateSignal(opts?.signal);
      if (typeof variant === "string") {
        return this.run((h) => native.startParse(h, variant), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startParseBatch(h, items), signal);
    });
  }

  validate(variant: string, options?: ValidateOptions): Promise<ValidationResult>;
  validate(
    variants: Iterable<string>,
    options?: ValidateOptions,
  ): Promise<Array<ValidationResult | ItemError>>;
  validate(
    variant: string | Iterable<string>,
    options?: ValidateOptions,
  ): Promise<ValidationResult | Array<ValidationResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "checkRef", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      const checkRef = opts?.checkRef ?? true;
      if (typeof variant === "string") {
        return this.run((h) => native.startValidate(h, variant, assembly, checkRef), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startValidateBatch(h, items, assembly, checkRef), signal);
    });
  }

  normalize(variant: string, options?: NormalizeOptions): Promise<NormalizeResult>;
  normalize(
    variants: Iterable<string>,
    options?: NormalizeOptions,
  ): Promise<Array<NormalizeResult | ItemError>>;
  normalize(
    variant: string | Iterable<string>,
    options?: NormalizeOptions,
  ): Promise<NormalizeResult | Array<NormalizeResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "shift", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      const shift = opts?.shift ?? "3prime";
      if (typeof variant === "string") {
        return this.run((h) => native.startNormalize(h, variant, assembly, shift), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startNormalizeBatch(h, items, assembly, shift), signal);
    });
  }

  search(variant: string, options?: SearchOptions): Promise<SearchResult>;
  search(
    variants: Iterable<string>,
    options?: SearchOptions,
  ): Promise<Array<SearchResult | ItemError>>;
  search(
    variant: string | Iterable<string>,
    options?: SearchOptions,
  ): Promise<SearchResult | Array<SearchResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      if (typeof variant === "string") {
        return this.run((h) => native.startSearch(h, variant, assembly), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startSearchBatch(h, items, assembly), signal);
    });
  }

  gene(gene: string, options?: GeneOptions): Promise<Gene> {
    return this.safePromise(async () => {
      const opts = readOptions(options, ["assembly", "signal"]);
      const signal = validateSignal(opts?.signal);
      const name = asGene(gene);
      const answer = await this.run((h) => native.startGene(h, name, opts?.assembly), signal);
      return readGene(answer.json ?? "{}", answer.unknown);
    });
  }

  async *geneVariants(
    gene: string,
    options?: GeneOptions,
  ): AsyncGenerator<GeneVariant, void, undefined> {
    const opts = readOptions(options, ["assembly", "signal"]);
    yield* this.runGeneVariants(asGene(gene), opts?.assembly, validateSignal(opts?.signal));
  }

  private async *runGeneVariants(
    gene: string,
    assembly: string | undefined,
    signal: AbortSignal | undefined,
  ): AsyncGenerator<GeneVariant, void, undefined> {
    let pages: NativeGeneVariants | undefined;
    let seen = 0;
    let startedPages = false;
    try {
      await this.run((h) => {
        const started = native.startGeneVariants(h, gene, assembly);
        pages = started.pages;
        return started;
      }, signal);
      startedPages = true;
      while (true) {
        const page = await this.run(() => native.startGenePage(pages!), signal);
        if (page.json === undefined) {
          return;
        }
        for (const variant of readVariants(page.json, page.unknown)) {
          if (signal?.aborted) {
            throw signal.reason;
          }
          seen += 1;
          yield variant;
        }
      }
    } catch (err) {
      if (startedPages && err instanceof HgvsError) {
        err.completed = [];
        err.firstUnfinished = seen + 1;
      }
      throw err;
    } finally {
      if (pages) {
        native.closeGeneVariants(pages);
      }
    }
  }

  transcripts(variant: string, options?: TranscriptsOptions): Promise<AnnotationResult>;
  transcripts(
    variants: Iterable<string>,
    options?: TranscriptsOptions,
  ): Promise<Array<AnnotationResult | ItemError>>;
  transcripts(
    variant: string | Iterable<string>,
    options?: TranscriptsOptions,
  ): Promise<AnnotationResult | Array<AnnotationResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      if (typeof variant === "string") {
        return this.run((h) => native.startTranscripts(h, variant, assembly), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startTranscriptsBatch(h, items, assembly), signal);
    });
  }

  gToC(variant: string, options?: GToCOptions): Promise<GToCResult>;
  gToC(
    variants: Iterable<string>,
    options?: GToCOptions,
  ): Promise<Array<GToCResult | ItemError>>;
  gToC(
    variant: string | Iterable<string>,
    options?: GToCOptions,
  ): Promise<GToCResult | Array<GToCResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "normalize", "transcript", "signal"]);
      const signal = validateSignal(opts?.signal);
      const transcript = opts?.transcript;
      const assembly = opts?.assembly;
      const normalize = opts?.normalize ?? true;
      if (typeof variant === "string") {
        return this.run(
          (h) => native.startGToC(h, variant, transcript, assembly, normalize),
          signal,
        );
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run(
        (h) => native.startGToCBatch(h, items, transcript, assembly, normalize),
        signal,
      );
    });
  }

  cToG(variant: string, options?: CToGOptions): Promise<CToGResult>;
  cToG(
    variants: Iterable<string>,
    options?: CToGOptions,
  ): Promise<Array<CToGResult | ItemError>>;
  cToG(
    variant: string | Iterable<string>,
    options?: CToGOptions,
  ): Promise<CToGResult | Array<CToGResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "inPar", "normalize", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      const inPar = opts?.inPar;
      const normalize = opts?.normalize ?? true;
      if (typeof variant === "string") {
        return this.run((h) => native.startCToG(h, variant, assembly, inPar, normalize), signal);
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run((h) => native.startCToGBatch(h, items, assembly, inPar, normalize), signal);
    });
  }

  cToP(variant: string, options?: CToPOptions): Promise<ProteinProjectionResult>;
  cToP(
    variants: Iterable<string>,
    options?: CToPOptions,
  ): Promise<Array<ProteinProjectionResult | ItemError>>;
  cToP(
    variant: string | Iterable<string>,
    options?: CToPOptions,
  ): Promise<ProteinProjectionResult | Array<ProteinProjectionResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, ["assembly", "threeLetter", "predicted", "signal"]);
      const signal = validateSignal(opts?.signal);
      const assembly = opts?.assembly;
      const threeLetter = opts?.threeLetter ?? true;
      const predicted = opts?.predicted ?? true;
      if (typeof variant === "string") {
        return this.run(
          (h) => native.startCToP(h, variant, assembly, threeLetter, predicted),
          signal,
        );
      }
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run(
        (h) => native.startCToPBatch(h, items, assembly, threeLetter, predicted),
        signal,
      );
    });
  }

  annotate(variant: string, options?: AnnotateOptions): Promise<AnnotationResult>;
  annotate(
    variants: Iterable<string>,
    options?: AnnotateOptions,
  ): Promise<Array<AnnotationResult | ItemError>>;
  annotate(
    variant: string | Iterable<string>,
    options?: AnnotateOptions,
  ): Promise<AnnotationResult | Array<AnnotationResult | ItemError>> {
    return this.safePromise(() => {
      const opts = readOptions(options, annotateOptions);
      const signal = validateSignal(opts?.signal);
      if (signal?.aborted) {
        return Promise.reject(signal.reason);
      }
      const transcripts = asTranscripts(opts?.transcripts);
      const fields = asStringList(opts?.fields, "fields");
      const assembly = opts?.assembly;
      if (typeof variant === "string") {
        return this.run(
          (h) => native.startAnnotate(h, variant, assembly, transcripts, fields),
          signal,
        );
      }
      this.ensureOpen();
      const items = stringEntries(variant, "variants");
      if (items.length === 0) {
        return Promise.resolve([]);
      }
      return this.run(
        (h) => native.startAnnotateBatch(h, items, assembly, transcripts, fields),
        signal,
      );
    });
  }

  openLine(
    answer: AnnotationResult,
    line: SummaryLine,
    options?: CallOptions,
  ): Promise<AnnotationResult | Gene> {
    return this.safePromise(async () => {
      const signal = validateSignal(readOptions(options, ["signal"])?.signal);
      const { fields, transcripts, address } = line.open ?? {};
      const opened = await this.run(
        (h) =>
          native.startOpenLine(
            h, answer.input, answer.assembly, asStringList(fields, "fields"), transcripts, address,
          ),
        signal,
      );
      return opened.variant ?? readGene(opened.json ?? "{}", opened.unknown);
    });
  }

  async *annotateStream(
    variants: Iterable<string> | AsyncIterable<string>,
    options?: AnnotateOptions,
  ): AsyncGenerator<AnnotationResult | ItemError, void, undefined> {
    if (typeof variants === "string") {
      throw new TypeError(
        "annotateStream expects an iterable or async iterable of variant strings, not a single string",
      );
    }
    const opts = readOptions(options, annotateOptions);
    const signal = validateSignal(opts?.signal);
    const transcripts = asTranscripts(opts?.transcripts);
    const fields = asStringList(opts?.fields, "fields");
    yield* this.runAnnotateStream(variants, opts?.assembly, transcripts, fields, signal);
  }

  private async *runAnnotateStream(
    variants: Iterable<string> | AsyncIterable<string>,
    assembly: string | undefined,
    transcripts: string | string[] | undefined,
    fields: string[] | undefined,
    signal: AbortSignal | undefined,
  ): AsyncGenerator<AnnotationResult | ItemError, void, undefined> {
    const asyncIterFn = (variants as AsyncIterable<string>)[Symbol.asyncIterator];
    const syncIterFn = (variants as Iterable<string>)[Symbol.iterator];
    const iterator: AsyncIterator<string> | Iterator<string> =
      typeof asyncIterFn === "function"
        ? asyncIterFn.call(variants)
        : typeof syncIterFn === "function"
          ? syncIterFn.call(variants)
          : (() => {
              throw new TypeError("annotateStream expects an iterable or async iterable");
            })();

    let exhausted = false;
    let inputFailed = false;
    let errored = false;
    let seen = 0;
    try {
      while (true) {
        if (signal?.aborted) {
          throw signal.reason;
        }
        this.ensureOpen();
        const chunk: string[] = [];
        // It grows once the client has learned the service's limit.
        const batchWindow = native.batchWindow(this.handle);
        let started = 0;
        while (chunk.length < batchWindow) {
          if (signal?.aborted) {
            throw signal.reason;
          }
          const next = await nextWithSignal(iterator, signal);
          if (next.kind === "aborted") {
            throw next.reason;
          }
          if (next.kind === "inputError") {
            inputFailed = true;
            throw next.error;
          }
          if (next.result.done) {
            exhausted = true;
            break;
          }
          chunk.push(stringEntry(next.result.value, seen + chunk.length + 1, "variants"));
          // A slow input can't be interrupted, so look at the time after each item.
          const now = performance.now();
          if (chunk.length === 1) {
            started = now;
          } else if (now - started >= LONGEST_WAIT_MS) {
            break;
          }
        }
        if (chunk.length === 0) {
          return;
        }
        let outcomes: Array<AnnotationResult | ItemError>;
        let failure: HgvsError | undefined;
        try {
          outcomes = await this.run(
            (h) => native.startAnnotateBatch(h, chunk, assembly, transcripts, fields),
            signal,
          );
        } catch (err) {
          if (!(err instanceof HgvsError)) throw err;
          failure = err;
          outcomes = (err.completed ?? []) as Array<AnnotationResult | ItemError>;
        }
        for (const outcome of outcomes) {
          if (signal?.aborted) {
            throw signal.reason;
          }
          seen += 1;
          yield outcome;
        }
        if (failure) {
          failure.completed = [];
          failure.firstUnfinished = seen + 1;
          throw failure;
        }
        if (exhausted) {
          return;
        }
      }
    } catch (err) {
      errored = true;
      throw err;
    } finally {
      if (!exhausted && !inputFailed && typeof iterator.return === "function") {
        if (errored) {
          try {
            Promise.resolve(iterator.return()).catch(() => {});
          } catch {
            // Swallow cleanup failure so it cannot mask the original error.
          }
        } else {
          await iterator.return();
        }
      }
    }
  }
}

let moduleClient: ClientImpl | null = null;
let moduleExplicit = false;
let moduleEnvSnap: string | null = null;

function getModuleClient(): ClientImpl {
  if (moduleExplicit && moduleClient !== null) {
    return moduleClient;
  }
  const snap = envSnapshot();
  if (moduleClient === null || moduleEnvSnap !== snap) {
    moduleClient = new ClientImpl();
    moduleEnvSnap = snap;
  }
  return moduleClient;
}

export function fileClient(client?: HgvsClient): NativeClientHandle {
  if (client === undefined) return getModuleClient().ensureOpen();
  if (!(client instanceof ClientImpl)) throw new TypeError("Use a client from createClient().");
  return client.ensureOpen();
}

export function createClient(options?: ClientOptions): HgvsClient {
  return new ClientImpl(options);
}

export function configure(options?: ClientOptions): void {
  const hasExplicit =
    options !== undefined &&
    Object.values(options).some((val) => val !== undefined);
  if (!hasExplicit) {
    moduleClient = null;
    moduleExplicit = false;
    moduleEnvSnap = null;
    return;
  }
  moduleClient = new ClientImpl(options);
  moduleExplicit = true;
  moduleEnvSnap = null;
}

function withModuleClient<T>(fn: (client: ClientImpl) => Promise<T>): Promise<T> {
  try {
    return fn(getModuleClient());
  } catch (err) {
    return Promise.reject(err);
  }
}

export function info(options?: CallOptions): Promise<ServiceInfo> {
  return withModuleClient((client) => client.info(options));
}

export function parse(variant: string, options?: CallOptions): Promise<ParseResult>;
export function parse(
  variants: Iterable<string>,
  options?: CallOptions,
): Promise<Array<ParseResult | ItemError>>;
export function parse(
  variant: string | Iterable<string>,
  options?: CallOptions,
): Promise<ParseResult | Array<ParseResult | ItemError>> {
  return withModuleClient<ParseResult | Array<ParseResult | ItemError>>((client) =>
    typeof variant === "string" ? client.parse(variant, options) : client.parse(variant, options),
  );
}

export function validate(variant: string, options?: ValidateOptions): Promise<ValidationResult>;
export function validate(
  variants: Iterable<string>,
  options?: ValidateOptions,
): Promise<Array<ValidationResult | ItemError>>;
export function validate(
  variant: string | Iterable<string>,
  options?: ValidateOptions,
): Promise<ValidationResult | Array<ValidationResult | ItemError>> {
  return withModuleClient<ValidationResult | Array<ValidationResult | ItemError>>((client) =>
    typeof variant === "string"
      ? client.validate(variant, options)
      : client.validate(variant, options),
  );
}

export function normalize(variant: string, options?: NormalizeOptions): Promise<NormalizeResult>;
export function normalize(
  variants: Iterable<string>,
  options?: NormalizeOptions,
): Promise<Array<NormalizeResult | ItemError>>;
export function normalize(
  variant: string | Iterable<string>,
  options?: NormalizeOptions,
): Promise<NormalizeResult | Array<NormalizeResult | ItemError>> {
  return withModuleClient<NormalizeResult | Array<NormalizeResult | ItemError>>((client) =>
    typeof variant === "string"
      ? client.normalize(variant, options)
      : client.normalize(variant, options),
  );
}

export function search(
  variant: string,
  options?: SearchOptions,
): Promise<SearchResult>;
export function search(
  variants: Iterable<string>,
  options?: SearchOptions,
): Promise<Array<SearchResult | ItemError>>;
export function search(
  variant: string | Iterable<string>,
  options?: SearchOptions,
): Promise<SearchResult | Array<SearchResult | ItemError>> {
  return withModuleClient<SearchResult | Array<SearchResult | ItemError>>(
    (client) =>
      typeof variant === "string"
        ? client.search(variant, options)
        : client.search(variant, options),
  );
}

/**
 * Count a gene's variants in ClinVar, for inherited disease and for tumors apart. The answer also has
 * up to ten variants of each to read first, what isn't listed and why, and the gene's transcripts.
 * A gene without a record is an answer with zero variants. `NotFoundError` means that we have
 * nothing under this name.
 */
export function gene(gene: string, options?: GeneOptions): Promise<Gene> {
  return withModuleClient((client) => client.gene(gene, options));
}

/**
 * Go through the variants the service can list for a gene, in its order. The pages are asked for while you read,
 * `parallel` at once. A loop that ends without an error has seen every listed variant. If a page fails or
 * the service gets new data in the middle, the `HgvsError` says how far the list got, in its message
 * and in `firstUnfinished`.
 */
export async function* geneVariants(
  gene: string,
  options?: GeneOptions,
): AsyncGenerator<GeneVariant, void, undefined> {
  yield* getModuleClient().geneVariants(gene, options);
}

export function transcripts(
  variant: string,
  options?: TranscriptsOptions,
): Promise<AnnotationResult>;
export function transcripts(
  variants: Iterable<string>,
  options?: TranscriptsOptions,
): Promise<Array<AnnotationResult | ItemError>>;
export function transcripts(
  variant: string | Iterable<string>,
  options?: TranscriptsOptions,
): Promise<AnnotationResult | Array<AnnotationResult | ItemError>> {
  return withModuleClient<AnnotationResult | Array<AnnotationResult | ItemError>>(
    (client) =>
      typeof variant === "string"
        ? client.transcripts(variant, options)
        : client.transcripts(variant, options),
  );
}

export function gToC(variant: string, options?: GToCOptions): Promise<GToCResult>;
export function gToC(
  variants: Iterable<string>,
  options?: GToCOptions,
): Promise<Array<GToCResult | ItemError>>;
export function gToC(
  variant: string | Iterable<string>,
  options?: GToCOptions,
): Promise<GToCResult | Array<GToCResult | ItemError>> {
  return withModuleClient<GToCResult | Array<GToCResult | ItemError>>((client) =>
    typeof variant === "string" ? client.gToC(variant, options) : client.gToC(variant, options),
  );
}

export function cToG(variant: string, options?: CToGOptions): Promise<CToGResult>;
export function cToG(
  variants: Iterable<string>,
  options?: CToGOptions,
): Promise<Array<CToGResult | ItemError>>;
export function cToG(
  variant: string | Iterable<string>,
  options?: CToGOptions,
): Promise<CToGResult | Array<CToGResult | ItemError>> {
  return withModuleClient<CToGResult | Array<CToGResult | ItemError>>((client) =>
    typeof variant === "string" ? client.cToG(variant, options) : client.cToG(variant, options),
  );
}

export function cToP(variant: string, options?: CToPOptions): Promise<ProteinProjectionResult>;
export function cToP(
  variants: Iterable<string>,
  options?: CToPOptions,
): Promise<Array<ProteinProjectionResult | ItemError>>;
export function cToP(
  variant: string | Iterable<string>,
  options?: CToPOptions,
): Promise<ProteinProjectionResult | Array<ProteinProjectionResult | ItemError>> {
  return withModuleClient<ProteinProjectionResult | Array<ProteinProjectionResult | ItemError>>(
    (client) =>
      typeof variant === "string" ? client.cToP(variant, options) : client.cToP(variant, options),
  );
}

export function annotate(variant: string, options?: AnnotateOptions): Promise<AnnotationResult>;
export function annotate(
  variants: Iterable<string>,
  options?: AnnotateOptions,
): Promise<Array<AnnotationResult | ItemError>>;
export function annotate(
  variant: string | Iterable<string>,
  options?: AnnotateOptions,
): Promise<AnnotationResult | Array<AnnotationResult | ItemError>> {
  return withModuleClient<AnnotationResult | Array<AnnotationResult | ItemError>>((client) =>
    typeof variant === "string"
      ? client.annotate(variant, options)
      : client.annotate(variant, options),
  );
}

/**
 * Ask for everything behind a line of `answer.summary`. The line about a gene gives a `Gene`. Any
 * other gives the variant with the parts that the line is about, or the same variant on another
 * genome build.
 */
export function openLine(
  answer: AnnotationResult,
  line: SummaryLine,
  options?: CallOptions,
): Promise<AnnotationResult | Gene> {
  return withModuleClient((client) => client.openLine(answer, line, options));
}

export async function* annotateStream(
  variants: Iterable<string> | AsyncIterable<string>,
  options?: AnnotateOptions,
): AsyncGenerator<AnnotationResult | ItemError, void, undefined> {
  yield* getModuleClient().annotateStream(variants, options);
}

/**
 * One classification in one line, with what a tumor tier is about, such as
 * `Tier I - Strong, for resistance to a drug (1)`. The number counts the submissions. A tier alone
 * means that the service doesn't say.
 */
export function classificationSummary(entry: ClinVarClassification): string {
  const use = ({ assertionType, clinicalSignificance }: Pick<ClinVarStatement, "assertionType" | "clinicalSignificance">) => ({
    assertion_type: assertionType,
    clinical_significance: clinicalSignificance,
  });
  const statements = entry.statements?.map((one) => ({ text: one.text, ...use(one), submissions: one.submissions }));
  return native.classificationSummary(JSON.stringify({ kind: entry.kind, text: entry.text, ...use(entry), statements }));
}

/**
 * Where ClinVar has a change without a record of its own, in a few words, such as
 * `Only together with others`, `As the haplotype CYP2C19*10` or `Name listed for another change`.
 * `undefined` if it has the change in a record of its own, or not at all.
 */
export function clinvarElsewhere(clinvar: ClinVar): string | undefined {
  const { onlyTogether, asHaplotype, listedByName } = clinvar;
  if (clinvar.records || (!onlyTogether && !asHaplotype && !listedByName)) return undefined;
  const others = (one: ClinVarCombination) => one.with.map(({ variantId, ...other }) => ({ ...other, variant_id: variantId }));
  return native.clinvarElsewhere(JSON.stringify({
    status: clinvar.status,
    only_together: onlyTogether && {
      variant_id: onlyTogether.variantId,
      combinations: onlyTogether.combinations.map((one) => ({ variant_id: one.variantId, with: others(one) })),
    },
    as_haplotype: asHaplotype && { variant_id: asHaplotype.variantId, name: asHaplotype.name },
    listed_by_name: listedByName?.map(({ variantId, ...one }) => ({ ...one, variant_id: variantId })),
  }));
}

/**
 * One count of a gene in one line, with what a tumor tier is about, such as
 * `Tier I - Strong, for diagnosis (15), a poorer outlook (1)`. The numbers count the variants.
 */
export function geneCountSummary(count: GeneCount): string {
  const statements = count.uses?.map(({ variants, ...use }) => ({ ...use, text: count.text, submissions: variants }));
  return classificationSummary({ kind: count.kind, text: count.text, statements } as ClinVarClassification);
}
