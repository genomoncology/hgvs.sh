import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));

export function repoRoot() {
  if (process.env.HGVS_REPO_ROOT) {
    return process.env.HGVS_REPO_ROOT;
  }
  return path.resolve(__dirname, "../../..");
}

export function loadConformance(relPath) {
  const full = path.join(repoRoot(), "conformance", relPath);
  return JSON.parse(fs.readFileSync(full, "utf8"));
}

export const SAMPLE_INFO = loadConformance("info/two-builds.json");

export const SAMPLE_NORMALIZE_3PRIME = loadConformance("normalize/shift-3prime.json");

export const SAMPLE_NORMALIZE_5PRIME = {
  ...SAMPLE_NORMALIZE_3PRIME,
  hgvs_g: "NC_000001.11:g.12722683_12722684del",
  shift: "5prime",
  moved_by: -5,
};

// The only transcript here with a place on both X and Y. Any other keeps its own.
const PAR_VARIANT = "NM_002186.2:c.27A>T";
const PAR_PLACEMENTS = {
  X: {
    hgvs_g: "NC_000023.11:g.155997786A>T",
    allele_key: { chrom: "X", pos: 155997786, ref: "A", alt: "T" },
  },
  Y: {
    hgvs_g: "NC_000024.10:g.57184306A>T",
    allele_key: { chrom: "Y", pos: 57184306, ref: "A", alt: "T" },
  },
};

// A service refuses an empty name in its place.
const emptyName = {
  input: "", status: "error", error: { code: "invalid_input", message: "Check the HGVS syntax." },
};

function reply(payload, one) {
  if (!payload.variants) {
    const body = one(payload.variant);
    return { status: body.status === "error" ? 422 : 200, body };
  }
  const body = {};
  body.results = payload.variants.map((input) => {
    if (!input) return emptyName;
    const { assembly, releases, canonical_set, ...row } = one(input);
    Object.assign(body, { assembly, releases, canonical_set });
    return { input, ...row };
  });
  return { status: 200, body };
}

/** What a real service answered to the same address. The pages were asked for by the typed name. */
function recordedGene(path) {
  const { replies } = loadConformance("gene/replies.json");
  const one = replies[path.replace("/gene/H4C16/", "/gene/H4-16/")] ?? replies["/no-such-address"];
  return { status: one.http_status, body: one.reply };
}

export function conformanceHandler(call) {
  if (call.method === "GET" && call.path === "/info") {
    return { status: 200, body: SAMPLE_INFO };
  }
  if (call.method === "GET") return recordedGene(call.path);

  const payload = { assembly: "GRCh38", ...call.jsonBody };

  if (call.path === "/parse") {
    const genomic = loadConformance("parse/genomic.json");
    const protein = loadConformance("parse/protein.json");

    return reply(payload, (v) => {
      if (v === genomic.input) return genomic;
      if (v === protein.input) return protein;
      if (v === "not-hgvs") {
        return {
          status: "error",
          error: {
            code: "invalid_input",
            message: "Invalid HGVS expression",
            details: { span: [0, v.length] },
            request_id: "req-parse-bad",
          },
        };
      }
      return { ...genomic, input: v, hgvs: v };
    });
  }

  if (call.path === "/search") {
    // What a real service answered to the same search.
    const recorded = loadConformance("search/replies.json")[payload.assembly];
    if (!payload.variants) {
      const one = recorded.single[payload.variant];
      if (one) return { status: one.http_status, body: one.reply };
      const { reply } = recorded.single["BRAF V600E"];
      return { status: 200, body: { ...reply, input: payload.variant } };
    }
    const { results, ...shared } = recorded.paper.reply;
    const rows = payload.variants.map(
      (input) => results.find((row) => row.input === input) ?? { ...results[0], input },
    );
    return { status: 200, body: { ...shared, results: rows } };
  }

  if (call.path === "/validate") {
    const mismatch = loadConformance("validate/mismatch.json");

    const oneVal = (v, assembly, checkRef) => {
      if (v === mismatch.input && checkRef) {
        return { ...mismatch, assembly, status: "ok" };
      }
      if (v === "not-hgvs") {
        return {
          status: "ok",
          input: v,
          assembly,
          valid: false,
          syntax_ok: false,
          reference_ok: null,
          issues: [{ code: "invalid_input", message: "Invalid syntax" }],
        };
      }
      return {
        status: "ok",
        input: v,
        assembly,
        valid: true,
        syntax_ok: true,
        reference_ok: checkRef ? true : null,
        issues: [],
      };
    };

    return reply(payload, (v) => oneVal(v, payload.assembly, payload.check_ref));
  }

  const template = {
    "/normalize": payload?.shift === "5prime" ? SAMPLE_NORMALIZE_5PRIME : SAMPLE_NORMALIZE_3PRIME,
    "/transcripts": "transcripts/overlap.json",
    "/map/g-to-c": "map/to-transcript.json",
    "/map/c-to-g": "map/to-genome.json",
    "/map/c-to-p": "map/protein.json",
  }[call.path];
  if (template) {
    const base = typeof template === "string" ? loadConformance(template) : template;
    if (payload.transcript) {
      base.transcript = payload.transcript;
      base.hgvs_c = `${payload.transcript}:c.1799T>A`;
    }
    if (base.protein) {
      const change = payload.three_letter ? "Val600Glu" : "V600E";
      base.protein.hgvs_p = "NP_004324.2:p." + (payload.predicted ? `(${change})` : change);
    }
    return reply(payload, (input) => ({
      ...base,
      ...(input === PAR_VARIANT ? PAR_PLACEMENTS[payload.in_par] : {}),
      input,
      assembly: payload.assembly,
    }));
  }

  if (call.path === "/annotate") {
    // One variant can come without them. Then an older service gives these two.
    const fields = payload.fields ?? ["names", "clinvar"];
    const wants = (pathStr) =>
      fields.some(
        (f) => f === pathStr || pathStr.startsWith(`${f}.`) || f.startsWith(`${pathStr}.`),
      );
    const wantNames = wants("names");
    const wantCatalog = wants("names.catalog");
    const wantStrand = wants("names.strand");
    const wantLabel = wants("names.label");
    const wantProtein = wants("names.protein");
    const wantHgvsP = wants("names.protein.hgvs_p");
    const wantLocation = wants("names.location");
    const wantLocRegion = wants("names.location.region");
    const wantLocNumber = wants("names.location.number");
    const wantLocTotal = wants("names.location.total");
    const wantClinvar = wants("clinvar");
    const wantClasses = wants("clinvar.records.classifications");
    const wantReview = wants("clinvar.records.classifications.review_status");

    const buildRow = (v) => {
      const isBraf = v === "chr7|140753336|A|T" || v === "NM_004333.6:c.1799T>A";
      const row = {
        status: "ok",
        input: v,
        hgvs_g: "NC_000007.14:g.140753336A>T",
      };
      if (wantNames) {
        const nameObj = {
          transcript: isBraf ? "NM_004333.6" : "NM_999999999.1",
          gene: isBraf ? "BRAF" : "SYNGENE",
          canonical: true,
          hgvs_c: isBraf ? "NM_004333.6:c.1799T>A" : "NM_999999999.1:c.4G>A",
        };
        if (wantCatalog) {
          nameObj.catalog = "refseq";
        }
        if (wantStrand) {
          nameObj.strand = isBraf ? "-" : "+";
        }
        if (wantLabel) {
          nameObj.label = "mane_select";
        }
        if (isBraf && wants("names.mane_ensembl")) nameObj.mane_ensembl = "ENST00000646891.2";
        if (wantProtein) {
          const protObj = { prediction: "known" };
          if (wantHgvsP) {
            protObj.hgvs_p = isBraf
              ? "NP_004324.2:p.(Val600Glu)"
              : "NP_999999999.1:p.(Ala2Thr)";
          }
          nameObj.protein = protObj;
        }
        if (wantLocation) {
          const locObj = {};
          if (wantLocRegion) locObj.region = "exon";
          if (wantLocNumber) locObj.number = isBraf ? 15 : 1;
          if (wantLocTotal) locObj.total = isBraf ? 18 : 1;
          nameObj.location = locObj;
        }
        row.names = [nameObj];
        row.names_available = isBraf ? 17 : 1;
      }
      if (wantClinvar) {
        const rec = { variant_id: isBraf ? 13961 : 900000001 };
        if (wantClasses) {
          if (isBraf) {
            const c1 = {
              kind: "germline",
              text: "Conflicting classifications of pathogenicity",
            };
            if (wantReview) {
              c1.review_status = "criteria provided, conflicting classifications";
            }
            const c2 = { kind: "germline", text: null };
            rec.classifications = [c1, c2];
          } else {
            rec.classifications = [
              { kind: "germline", text: "Pathogenic" },
              { kind: "germline", text: null },
            ];
          }
        }
        row.clinvar = { records: [rec] };
      }
      return row;
    };

    const buildReleases = (isBraf) => {
      const releases = {};
      if (wantNames) releases.names = isBraf ? "2026-12-23" : "synthetic";
      if (wantClinvar) releases.clinvar = isBraf ? "2026_May" : "synthetic";
      return releases;
    };

    if ("variants" in payload) {
      const isBrafBatch = payload.variants.some(
        (v) => v === "chr7|140753336|A|T" || v === "NM_004333.6:c.1799T>A",
      );
      const env = {
        assembly: payload.assembly,
        releases: buildReleases(isBrafBatch),
        results: payload.variants.map((input) => (input ? buildRow(input) : emptyName)),
      };
      if (wantNames) env.canonical_set = "mane";
      return { status: 200, body: env };
    }
    const v = payload.variant;
    const isBraf = v === "chr7|140753336|A|T" || v === "NM_004333.6:c.1799T>A";
    const single = buildRow(v);
    single.assembly = payload.assembly;
    if (wantNames) single.canonical_set = "mane";
    single.releases = buildReleases(isBraf);
    return { status: 200, body: single };
  }

  return {
    status: 404,
    body: { error: { code: "not_found", message: "Unknown route" } },
  };
}

export class LoopbackServer {
  constructor({ replies = null, handler = null } = {}) {
    this._replies = replies ? [...replies] : null;
    this._handler = handler;
    this.calls = [];
    this.url = "";
    this._sockets = new Set();
    this._server = http.createServer((req, res) => {
      const chunks = [];
      req.on("data", (chunk) => chunks.push(chunk));
      req.on("end", async () => {
        const rawBody = Buffer.concat(chunks);
        const call = {
          method: req.method,
          path: req.url,
          headers: { ...req.headers },
          body: rawBody,
          get jsonBody() {
            return rawBody.length > 0 ? JSON.parse(rawBody.toString("utf8")) : null;
          },
          clientPort: req.socket.remotePort,
          onClose: (fn) => res.on("close", fn),
        };
        this.calls.push(call);
        let reply;
        try {
          if (this._replies !== null) {
            reply =
              this._replies.length > 0
                ? this._replies.shift()
                : {
                    status: 500,
                    body: {
                      error: {
                        code: "internal_error",
                        message: "Unexpected request",
                      },
                    },
                  };
          } else if (this._handler) {
            reply = await this._handler(call);
          } else {
            reply = conformanceHandler(call);
          }
          if (reply.onRequest) {
            await reply.onRequest(call);
          }
        } catch (err) {
          if (!res.destroyed) {
            res.statusCode = 500;
            res.end(
              JSON.stringify({
                error: { code: "internal_error", message: String(err) },
              }),
            );
          }
          return;
        }
        if (res.destroyed || req.socket.destroyed) {
          return;
        }
        if (reply.rawHttp !== undefined) {
          req.socket.end(reply.rawHttp);
          return;
        }
        let payload;
        if (Buffer.isBuffer(reply.body)) {
          payload = reply.body;
        } else if (typeof reply.body === "string") {
          payload = Buffer.from(reply.body, "utf8");
        } else {
          payload = Buffer.from(JSON.stringify(reply.body ?? {}), "utf8");
        }
        const headers = {
          "Content-Type": "application/json",
          "Content-Length": String(payload.length),
          ...(reply.headers ?? {}),
        };
        if (reply.closeConnection) {
          headers.Connection = "close";
        }
        res.writeHead(reply.status ?? 200, headers);
        res.end(payload);
      });
    });
    this._server.on("connection", (socket) => {
      this._sockets.add(socket);
      socket.on("close", () => this._sockets.delete(socket));
    });
  }

  async start() {
    await new Promise((resolve, reject) => {
      this._server.once("error", reject);
      this._server.listen(0, "127.0.0.1", () => {
        const addr = this._server.address();
        this.url = `http://127.0.0.1:${addr.port}`;
        resolve();
      });
    });
    return this;
  }

  async close() {
    for (const socket of this._sockets) {
      socket.destroy();
    }
    this._sockets.clear();
    await new Promise((resolve) => this._server.close(() => resolve()));
  }
}

export async function withServer(options, fn) {
  const server = new LoopbackServer(options);
  await server.start();
  try {
    return await fn(server);
  } finally {
    await server.close();
  }
}

/** Fields that no version knows. One has the name of our own object, and one steers any object that sets it. */
export const newFields = JSON.parse('{"new_field": "new value", "more": {"depth": [1, null]}, "__proto__": 3}');

/** Take the new fields out of a part. */
export function withoutNew(value) {
  const known = Object.entries(value).filter(([name]) => !Object.hasOwn(newFields, name));
  return [Object.fromEntries(known), Object.hasOwn(value, "new_field") && { more: newFields }];
}

/** Put them into every part of a reply. The names of releases are data. */
export function addEverywhere(value) {
  if (Array.isArray(value)) {
    value.forEach(addEverywhere);
  } else if (value !== null && typeof value === "object") {
    for (const [name, part] of Object.entries(value)) if (name !== "releases") addEverywhere(part);
    for (const [name, added] of Object.entries(newFields)) {
      Object.defineProperty(value, name, { value: added, enumerable: true, configurable: true, writable: true });
    }
  }
  return value;
}
