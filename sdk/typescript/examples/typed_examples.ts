import * as hgvs from "hgvs-sh";
import type {
  AnnotationResult,
  AssemblyInfo,
  CToGResult,
  GToCResult,
  HgvsClient,
  ItemError,
  NormalizeResult,
  SearchResult,
  ParseResult,
  ProteinProjectionResult,
  ServiceInfo,
  ValidationResult,
} from "hgvs-sh";
import {
  AuthError,
  ConfigError,
  HgvsError,
  InvalidInputError,
  LimitError,
  NotFoundError,
  RateLimitError,
  ReferenceMismatchError,
  TransportError,
} from "hgvs-sh";

export async function exerciseModuleLevel(url: string): Promise<void> {
  hgvs.configure({ url, assembly: "GRCh38", batchSize: 10 });

  const service: ServiceInfo = await hgvs.info();
  const firstBuild: AssemblyInfo | undefined = service.assemblies[0];
  const buildName: string | undefined = firstBuild?.name;
  const ranked: boolean | undefined = firstBuild?.transcriptRanking;
  const maxBatch: number = service.limits.maxBatchSize;
  void buildName;
  void ranked;
  void maxBatch;

  const parsed: ParseResult = await hgvs.parse("NC_000001.11:g.942934A>T");
  const spelling: string = parsed.hgvs;
  void spelling;

  const batch: Array<ParseResult | ItemError> = await hgvs.parse([
    "NC_000001.11:g.942934A>T",
    "not-hgvs",
  ]);
  for (const item of batch) {
    if (item.ok) {
      const c: string = item.hgvs;
      void c;
    } else {
      const code: string = item.error.code;
      void code;
    }
  }

  const validated: ValidationResult = await hgvs.validate("NC_000001.11:g.942934A>T", {
    checkRef: true,
  });
  const isValid: boolean = validated.valid;
  const refOk: boolean | null = validated.referenceOk;
  void isValid;
  void refOk;

  const normalized: NormalizeResult = await hgvs.normalize(
    "NC_000001.11:g.12722688_12722689delTT",
    { shift: "5prime" },
  );
  const pos: number = normalized.alleleKey.pos;
  void pos;

  const found: SearchResult = await hgvs.search("BRAF V600E");
  const reason: string | undefined = found.answer?.because;
  void reason;
  const changes: string[] = (found.changes ?? []).map((change) => change.hgvsC);
  const searched: Array<SearchResult | ItemError> = await hgvs.search(["BRAF V600E", "KRAS G12X"]);
  void changes;
  void searched;

  const txs: AnnotationResult = await hgvs.transcripts("NC_000001.11:g.2000000C>T");
  const selected: string | undefined = txs.canonical?.transcript;
  void selected;

  const mappedC: GToCResult = await hgvs.gToC("NC_000007.14:g.140753336A>T", {
    transcript: "NM_004333.6",
  });
  const hgvsC: string = mappedC.hgvsC;
  void hgvsC;

  const mappedG: CToGResult = await hgvs.cToG("NM_002186.2:c.27A>T", {
    inPar: "Y",
    normalize: true,
  });
  const hgvsG: string = mappedG.hgvsG;
  void hgvsG;

  const projection: ProteinProjectionResult = await hgvs.cToP("NM_004333.6:c.1799T>A", {
    threeLetter: true,
    predicted: true,
  });
  const hgvsP: string | undefined = projection.protein.hgvsP;
  void hgvsP;

  const ann: AnnotationResult = await hgvs.annotate("chr7|140753336|A|T", {
    transcripts: "canonical",
    fields: ["names", "clinvar"],
  });
  if (ann.canonical?.protein) {
    const pred: "known" | "unknown" | "absent" | "refused" = ann.canonical.protein.prediction;
    const protErrCode: string | undefined = ann.canonical.protein.error?.code;
    void pred;
    void protErrCode;
  }
  if (ann.clinvar?.records?.[0]) {
    const vid: number = ann.clinvar.records[0].variantId;
    void vid;
  }

  async function* asyncVariants(): AsyncGenerator<string> {
    yield "chr7|140753336|A|T";
  }

  for await (const entry of hgvs.annotateStream(asyncVariants())) {
    if (entry.ok) {
      const input: string = entry.input;
      void input;
    } else {
      const msg: string = entry.error.message;
      void msg;
    }
  }
}

export async function exerciseClient(url: string): Promise<void> {
  const client: HgvsClient = hgvs.createClient({
    url,
    assembly: "GRCh38",
    maxRetries: 1,
    timeoutMs: 5000,
  });
  const controller = new AbortController();
  try {
    const res: ParseResult = await client.parse("NC_000001.11:g.942934A>T", {
      signal: controller.signal,
    });
    void res;
  } catch (err: unknown) {
    if (
      err instanceof InvalidInputError ||
      err instanceof ReferenceMismatchError ||
      err instanceof NotFoundError ||
      err instanceof LimitError ||
      err instanceof AuthError ||
      err instanceof RateLimitError ||
      err instanceof ConfigError ||
      err instanceof TransportError ||
      err instanceof HgvsError
    ) {
      const code: string = err.code;
      const message: string = err.message;
      const requestId: string | undefined = err.requestId;
      const status: number | undefined = err.status;
      const firstUnfinished: number | undefined = err.firstUnfinished;
      const completed: Array<unknown> | undefined = err.completed;
      void code;
      void message;
      void requestId;
      void status;
      void firstUnfinished;
      void completed;
    }
  } finally {
    client.close();
  }
}

const url = process.env.HGVS_URL ?? "https://hgvs.sh";
await exerciseModuleLevel(url);
await exerciseClient(url);

export async function files(client: HgvsClient, signal: AbortSignal) {
  const v: hgvs.Vcf = await hgvs.openVcf("trio.vcf.gz", { client, signal, ped: "trio.ped" });
  try {
    const rows = await v.rows({ columns: ["child.depth", "pass", "position"], order: "position desc" });
    const depth: number | null | undefined = rows[0]?.["child.depth"];
    const pass: boolean | null | undefined = rows[0]?.pass;
    const why: string | null | undefined = rows[0]?.pass_state;
    const parts: hgvs.Slice[] = (await v.familyCounts({ within: "rare" })).parts;
    const bars: hgvs.Slice[] = (await v.shareBars({ who: "child" })).bars;
    const warning: number = (await v.unreadable()).count;
    await v.setNote(42, "A", "Review", { signal });
    await v.save("noted.vcf", { signal });
    console.log(depth, pass, why, parts, bars, warning);
  } finally { await v.close(); }
  const stream: hgvs.VcfStream = hgvs.streamVcf("case.vcf", { client, signal });
  for await (const row of stream) {
    const allele = row.alts[0];
    if (allele?.status === "error") console.log(row.pos, allele.error);
  }
  const table: hgvs.Table = await hgvs.openTable("variants.xlsx", { sheet: 1, client });
  try {
    console.log((await table.plan()).toSend.names);
    await table.annotate({ signal });
    const rows: hgvs.OneRow[] = await table.rows();
    const changes: hgvs.Difference[] = await table.differences();
    if (rows.length && !changes.length) await table.save("checked.xlsx");
  } finally { await table[Symbol.asyncDispose](); }
}

export async function firstPosition(stream: hgvs.VcfStream) {
  const item = await stream.next();
  // @ts-expect-error A finished stream has no row.
  const unchecked: hgvs.VcfRow = item.value;
  if (!item.done) return item.value.pos;
  const done: undefined = item.value;
  return done;
}

export async function readOneAndStop(stream: hgvs.VcfStream) {
  const iterator = stream[Symbol.asyncIterator]();
  const item = await iterator.next();
  // @ts-expect-error An empty iterator has no first row.
  const first: hgvs.VcfRow = item.value;
  const end = await iterator.return();
  // @ts-expect-error The return value may be undefined.
  const last: hgvs.VcfRow = end.value;
  return item.done ? undefined : item.value;
}
