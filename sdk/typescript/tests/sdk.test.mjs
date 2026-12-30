import test from "node:test";
import assert from "node:assert/strict";
import dns from "node:dns/promises";
import fs from "node:fs";
import fsp from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { spawnSync, spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { Worker } from "node:worker_threads";
import { gzipSync } from "node:zlib";

import {
  LoopbackServer,
  SAMPLE_INFO,
  conformanceHandler,
  loadConformance,
  repoRoot,
  withServer,
} from "./server.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKER_SCRIPT = path.join(__dirname, "worker.mjs");

function runNode(args, env = process.env, timeoutMs = 15000, onStdout = () => {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, args, {
      env,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let stdout = "";
    let stderr = "";
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      reject(new Error(`Subprocess timed out after ${timeoutMs}ms\nstdout: ${stdout}\nstderr: ${stderr}`));
    }, timeoutMs);
    child.stdout.on("data", (d) => {
      stdout += d.toString("utf8");
      onStdout(stdout);
    });
    child.stderr.on("data", (d) => {
      stderr += d.toString("utf8");
    });
    child.on("error", (err) => {
      clearTimeout(timer);
      reject(err);
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      resolve({ code, signal, stdout, stderr });
    });
  });
}

test("package metadata, installed location, licenses, and zero requests at import", async () => {
  const resolvedUrl = import.meta.resolve("hgvs-sh");
  const resolvedPath = fileURLToPath(resolvedUrl);
  const root = repoRoot();

  assert.ok(
    !resolvedPath.startsWith(root + path.sep),
    `expected installed tarball outside repo root, got ${resolvedPath}`,
  );
  const pkgDir = path.resolve(path.dirname(resolvedPath), "..");
  const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgDir, "package.json"), "utf8"));
  assert.equal(pkgJson.name, "hgvs-sh");
  assert.equal(pkgJson.type, "module");
  assert.equal(pkgJson.engines?.node, ">=22.0.0");
  assert.equal(pkgJson.bin, undefined);
  assert.equal(pkgJson.dependencies, undefined, "tarball must have no runtime dependencies");
  assert.equal(pkgJson.optionalDependencies, undefined);
  assert.equal(pkgJson.peerDependencies, undefined);
  assert.equal(
    fs.existsSync(path.join(pkgDir, "package-lock.json")),
    false,
    "tarball must not include package-lock.json",
  );
  const installedPackages = fs
    .readdirSync(path.resolve(pkgDir, ".."))
    .filter((entry) => !entry.startsWith("."));
  assert.deepEqual(installedPackages, ["hgvs-sh"], "clean install must install zero runtime dependencies");
  for (const script of ["preinstall", "install", "postinstall", "prepare"]) {
    assert.equal(pkgJson.scripts?.[script], undefined, `unexpected install script ${script}`);
  }
  assert.ok(fs.existsSync(path.join(pkgDir, "dist/index.d.ts")), "missing type declarations");

  for (const lic of ["LICENSE-MIT", "LICENSE-APACHE"]) {
    const shipped = fs.readFileSync(path.join(pkgDir, lic));
    const expected = fs.readFileSync(path.join(root, lic));
    assert.ok(shipped.equals(expected), `${lic} differs from repository root`);
  }

  await withServer({}, async (server) => {
    const prev = process.env.HGVS_URL;
    process.env.HGVS_URL = server.url;
    try {
      const hgvs = await import("hgvs-sh");
      assert.equal("pToC" in hgvs, false, "pToC must not be exported yet");
      hgvs.configure({ url: server.url });
      const client = hgvs.createClient({ url: server.url });
      assert.equal("pToC" in client, false, "pToC must not exist on client yet");
      client.close();
      hgvs.configure();
      assert.equal(server.calls.length, 0, "import/configure/createClient sent an HTTP request");
    } finally {
      if (prev === undefined) {
        delete process.env.HGVS_URL;
      } else {
        process.env.HGVS_URL = prev;
      }
    }
  });
});

test("all nine operations work at module level and on an isolated client with one POST per single lookup", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({}, async (server) => {
    hgvs.configure({ url: server.url, assembly: "GRCh38" });
    try {
      const info = await hgvs.info();
      assert.equal(info.version, "0.1.0");
      assert.equal(info.assemblies.length, 2);
      assert.equal(info.assemblies[0].name, "GRCh38");
      assert.equal(info.assemblies[0].transcriptRanking, true);
      assert.deepEqual(info.assemblies[0].catalogs, ["refseq"]);
      assert.equal(info.assemblies[1].name, "GRCh37");
      assert.equal(info.assemblies[1].transcriptRanking, false);
      assert.equal(info.limits.maxBatchSize, 25);
      assert.equal(info.limits.maxHgvsLen, 1000);
      assert.equal(info.limits.maxIndelSpan, 100000);
      assert.equal(info.limits.maxLiteralInsertLen, 10000);
      assert.equal(info.limits.maxBodyBytes, 1048576);
      assert.equal(server.calls.length, 1);
      assert.equal(server.calls[0].method, "GET");

      server.calls.length = 0;
      const parsed = await hgvs.parse("NC_000001.11:g.942934A>T");
      assert.equal(parsed.ok, true);
      assert.equal(parsed.hgvs, "NC_000001.11:g.942934A>T");
      assert.equal(parsed.syntax, "hgvs.g");
      assert.equal(server.calls.length, 1);
      assert.equal(server.calls[0].method, "POST");
      assert.equal(server.calls[0].path, "/parse");

      const badValid = await hgvs.validate("not-hgvs", { checkRef: false });
      assert.equal(badValid.ok, true);
      assert.equal(badValid.valid, false);
      assert.equal(badValid.syntaxOk, false);
      assert.equal(badValid.referenceOk, null);
      assert.equal(badValid.issues[0].code, "invalid_input");

      const mismatch = await hgvs.validate("NC_000001.11:g.942934A>T", { checkRef: true });
      assert.equal(mismatch.valid, false);
      assert.equal(mismatch.syntaxOk, true);
      assert.equal(mismatch.referenceOk, false);
      assert.equal(typeof mismatch.expectedRef, "string");
      assert.equal(typeof mismatch.observedRef, "string");
      assert.equal(mismatch.matchingAssembly, "GRCh37");
      assert.equal(mismatch.matchingName, "NC_000001.10:g.942934A>T");

      const norm = await hgvs.normalize("NC_000001.11:g.12722688_12722689delTT", {
        shift: "5prime",
      });
      assert.equal(norm.shift, "5prime");
      assert.equal(norm.alleleKey.pos, 12722695);
      assert.equal(norm.editKind, "del");
      assert.equal(norm.movedBy, -5);
      assert.equal(norm.leftBound, 12722683);
      assert.equal(norm.rightBound, 12722695);

      const txs = await hgvs.transcripts("NC_000001.11:g.2000000C>T");
      assert.equal(txs.names.length, 2);
      assert.equal(txs.names[0].catalog, "refseq");
      assert.equal(txs.names[0].gene, "CFAP74");
      assert.equal(txs.names[1].canonical, false);
      assert.equal(txs.canonical, txs.names[0]);
      assert.equal(txs.canonical.label, "mane_select");
      assert.equal(txs.canonical.maneEnsembl, "ENST00000682832.2");

      const g2c = await hgvs.gToC("NC_000007.14:g.140753336A>T", { transcript: "NM_004333.6" });
      assert.equal(g2c.hgvsC, "NM_004333.6:c.1799T>A");
      assert.equal(server.calls.at(-1).jsonBody.transcript, "NM_004333.6");
      assert.equal(g2c.label, "mane_select");
      assert.equal(g2c.maneEnsembl, "ENST00000646891.2");

      const c2g = await hgvs.cToG("NM_002186.2:c.27A>T", { inPar: "Y", normalize: false });
      assert.equal(c2g.alleleKey.chrom, "Y");
      assert.equal(c2g.hgvsG, "NC_000024.10:g.57184306A>T");

      const c2p = await hgvs.cToP("NM_004333.6:c.1799T>A", {
        threeLetter: false,
        predicted: false,
      });
      assert.equal(c2p.protein.prediction, "known");
      assert.equal(c2p.protein.hgvsP, "NP_004324.2:p.V600E");
      assert.deepEqual(c2p.location, { region: "exon", number: 15, total: 18 });
      assert.deepEqual(c2p.soTerms, ["SO:0001583"]);

      const ann = await hgvs.annotate("NM_004333.6:c.1799T>A", {
        transcripts: "canonical",
        fields: ["names.protein.hgvs_p", "clinvar.records.classifications"],
      });
      assert.equal(ann.canonical?.protein?.prediction, "known");
      assert.equal(ann.canonical?.protein?.hgvsP, "NP_004324.2:p.(Val600Glu)");
      assert.equal(ann.clinvar?.records?.[0].variantId, 13961);
      assert.deepEqual(
        ann.clinvar?.records?.[0].classifications?.map((c) => c.text),
        ["Conflicting classifications of pathogenicity", null],
      );

      // Isolated client mirrors all methods and respects close()
      const client = hgvs.createClient({ url: server.url, assembly: "GRCh38" });
      const clientParsed = await client.parse("NP_004324.2:p.(V600E)");
      assert.equal(clientParsed.hgvs, "NP_004324.2:p.(Val600Glu)");
      client.close();
      client.close(); // idempotent
      await assert.rejects(
        () => client.parse("NC_000001.11:g.942934A>T"),
        (err) => err instanceof hgvs.ConfigError && err.code === "client_closed",
      );
    } finally {
      hgvs.configure();
    }
  });
});

test("plain HTTP on a private network needs allowInsecureHttp", async () => {
  const hgvs = await import("hgvs-sh");
  const variant = "NC_000001.11:g.942934G>T";
  await withServer({}, async (server) => {
    // LOCALHOST reaches this computer, but isn't one of the names for it that the client knows.
    const url = server.url.replace("127.0.0.1", "LOCALHOST");
    const isConfigError = (err) => err instanceof hgvs.ConfigError;
    assert.throws(
      () => hgvs.createClient({ url }),
      (err) => isConfigError(err) && err.message.endsWith("Use HTTPS, or set allowInsecureHttp (HGVS_ALLOW_INSECURE_HTTP) to allow it."),
    );
    assert.throws(() => hgvs.createClient({ url, allowInsecureHttp: true, apiKey: "secret-key" }), isConfigError);
    assert.throws(() => hgvs.createClient({ url, allowInsecureHttp: "yes" }), isConfigError);
    assert.equal(server.calls.length, 0);

    const client = hgvs.createClient({ url, allowInsecureHttp: true });
    assert.equal((await client.parse(variant)).input, variant);
    client.close();
    assert.equal(server.calls.length, 1);
  });
});

test("settings precedence matches argument > env > profile > file > default and rejects nonempty apiKey", async () => {
  const hgvs = await import("hgvs-sh");
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "hgvs-node-cfg-"));
  try {
    await withServer({}, async (server) => {
      const cfgPath = path.join(tmpDir, "config.toml");
      fs.writeFileSync(
        cfgPath,
        [
          `url = "${server.url}"`,
          `assembly = "GRCh37"`,
          `batch_size = 4`,
          `fields = ["names.protein.hgvs_p"]`,
          `[profiles.clinical]`,
          `assembly = "GRCh38"`,
          `batch_size = 2`,
          `fields = ["names.protein.hgvs_p", "clinvar.records.variant_id"]`,
        ].join("\n"),
        "utf8",
      );

      // File defaults apply when no profile/env/arg overrides
      const fromFile = hgvs.createClient({ config: cfgPath });
      const resFile = await fromFile.transcripts("NC_000001.11:g.2000000C>T");
      assert.equal(resFile.assembly, "GRCh37");
      fromFile.close();

      // Profile overrides file
      const fromProfile = hgvs.createClient({ config: cfgPath, profile: "clinical" });
      const resProf = await fromProfile.transcripts("NC_000001.11:g.2000000C>T");
      assert.equal(resProf.assembly, "GRCh38");
      fromProfile.close();

      // Env overrides profile; explicit argument overrides env
      const prevAsm = process.env.HGVS_ASSEMBLY;
      process.env.HGVS_ASSEMBLY = "GRCh37";
      try {
        const fromEnv = hgvs.createClient({ config: cfgPath, profile: "clinical" });
        const resEnv = await fromEnv.transcripts("NC_000001.11:g.2000000C>T");
        assert.equal(resEnv.assembly, "GRCh37");
        fromEnv.close();

        const fromArg = hgvs.createClient({
          config: cfgPath,
          profile: "clinical",
          assembly: "GRCh38",
        });
        const resArg = await fromArg.transcripts("NC_000001.11:g.2000000C>T");
        assert.equal(resArg.assembly, "GRCh38");
        fromArg.close();
      } finally {
        if (prevAsm === undefined) delete process.env.HGVS_ASSEMBLY;
        else process.env.HGVS_ASSEMBLY = prevAsm;
      }

      // Nonempty apiKey rejected locally without sending a request or echoing secret
      const callsBefore = server.calls.length;
      const secret = "sk-never-echo-secret-999";
      assert.throws(
        () => hgvs.createClient({ url: server.url, apiKey: secret }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.code === "unsupported_config" &&
          !err.message.includes(secret),
      );
      assert.equal(server.calls.length, callsBefore);

      // Invalid URL or numeric settings throw ConfigError with shared setting messages
      assert.throws(
        () => hgvs.createClient({ url: "http://example.com" }),
        (err) => err instanceof hgvs.ConfigError && err.code === "invalid_url",
      );
      const typo = hgvs.createClient({ url: server.url, fields: ["clnvar"] });
      await assert.rejects(
        typo.annotate("test"),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.code === "invalid_config" &&
          err.message.includes("clnvar") &&
          err.message.includes("clinvar"),
      );
      typo.close();
      assert.throws(
        () => hgvs.createClient({ url: server.url, batchSize: 0 }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.message === "batchSize must be a positive whole number (1 or greater).",
      );
      assert.throws(
        () => hgvs.createClient({ url: server.url, maxRetries: -1 }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.message === "maxRetries must be a whole number from 0 to 4294967295.",
      );
      assert.throws(
        () => hgvs.createClient({ url: server.url, maxRetries: 4294967296 }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.message === "maxRetries must be a whole number from 0 to 4294967295.",
      );
      assert.throws(
        () => hgvs.createClient({ url: server.url, timeoutMs: 0 }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.message === "timeoutMs must be a whole number of milliseconds from 1 to 4294967295.",
      );
      assert.throws(
        () => hgvs.createClient({ url: server.url, timeoutMs: 4294967296 }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.message === "timeoutMs must be a whole number of milliseconds from 1 to 4294967295.",
      );
    });
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test("arrays and iterables preserve order and ItemError; empty input sends no request", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 2 });
    try {
      assert.deepEqual(await client.parse([]), []);
      assert.deepEqual(await client.parse(new Set()), []);
      assert.equal(server.calls.length, 0);

      function* gen() {
        yield "NC_000001.11:g.942934A>T";
        yield "not-hgvs";
        yield "NP_004324.2:p.(V600E)";
      }
      const items = await client.parse(gen());
      assert.equal(server.calls.length, 2, "batchSize=2 should send 2 chunks for 3 inputs");
      assert.equal(items.length, 3);
      assert.equal(items[0].ok, true);
      assert.equal(items[0].hgvs, "NC_000001.11:g.942934A>T");
      assert.equal(items[1].ok, false);
      assert.equal(items[1].error.code, "invalid_input");
      assert.equal(items[1].error.requestId, "req-parse-bad");
      assert.equal(items[2].ok, true);
      assert.equal(items[2].hgvs, "NP_004324.2:p.(Val600Glu)");
    } finally {
      client.close();
    }
  });
});

test("an entry that is not a string is refused by its position", async () => {
  const hgvs = await import("hgvs-sh");
  const v = "NC_000001.11:g.942934A>T";
  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 2, parallel: 1 });
    const refusal = (position, name, got) => ({
      name: "TypeError",
      message: `Entry ${position} of ${name} (counting from 1) must be a string, not ${got}.`,
    });
    try {
      for (const name of [
        "parse", "validate", "normalize", "search", "transcripts", "gToC", "cToG", "cToP", "annotate",
      ]) {
        await assert.rejects(client[name]([v, null, v]), refusal(2, "variants", "null"), name);
      }
      await assert.rejects(
        client.annotate(v, { fields: ["names", 7] }),
        refusal(2, "fields", "number"),
      );
      await assert.rejects(
        client.annotate(v, { transcripts: [undefined] }),
        refusal(1, "transcripts", "undefined"),
      );
      assert.equal(server.calls.length, 0, "a refused list must not send a request");

      const rows = [];
      await assert.rejects(async () => {
        for await (const row of client.annotateStream([v, v, v, null])) rows.push(row);
      }, refusal(4, "variants", "null"));
      assert.equal(rows.length, 2);
    } finally {
      client.close();
    }
  });
});

test("annotateStream reads sync and async iterables lazily and stops on break", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 2, parallel: 1 });
    try {
      let pulled = 0;
      let closed = false;
      async function* slowSource() {
        try {
          for (let i = 0; i < 6; i += 1) {
            pulled += 1;
            yield "NM_004333.6:c.1799T>A";
          }
        } finally {
          await new Promise((r) => setTimeout(r, 20));
          closed = true;
        }
      }

      const seen = [];
      for await (const item of client.annotateStream(slowSource())) {
        seen.push(item);
        if (seen.length === 1) {
          break;
        }
      }
      assert.equal(seen.length, 1);
      assert.equal(seen[0].ok, true);
      assert.equal(pulled, 2, "must pull only the first chunk of size 2");
      assert.equal(server.calls.length, 1, "must send only 1 chunk before break");
      assert.equal(closed, true, "break must close the input async iterator");

      // Sync iterable works too
      const syncOut = [];
      for await (const item of client.annotateStream([
        "NM_004333.6:c.1799T>A",
        "NM_004333.6:c.1799T>A",
        "NM_004333.6:c.1799T>A",
      ])) {
        syncOut.push(item);
      }
      assert.equal(syncOut.length, 3);
      assert.ok(syncOut.every((entry) => entry.ok));
    } finally {
      client.close();
    }
  });

  // Failed later chunk on annotateStream carries completed: [] and 1-based firstUnfinished
  const firstAnn = loadConformance("first-lookup/response.json");
  const rowAnn = { ...firstAnn };
  delete rowAnn.assembly;
  delete rowAnn.canonical_set;
  delete rowAnn.releases;
  await withServer(
    {
      replies: [
        {
          status: 200,
          body: {
            assembly: firstAnn.assembly,
            canonical_set: firstAnn.canonical_set,
            releases: firstAnn.releases,
            results: [rowAnn, rowAnn],
          },
        },
        {
          status: 500,
          body: { error: { code: "internal_error", message: "stream chunk 2 failed" } },
        },
      ],
    },
    async (server) => {
      const client = hgvs.createClient({
        url: server.url,
        batchSize: 2,
        parallel: 1,
        maxRetries: 0,
        fields: ["names", "clinvar"],
      });
      try {
        const yielded = [];
        await assert.rejects(
          async () => {
            for await (const item of client.annotateStream([
              firstAnn.input,
              firstAnn.input,
              firstAnn.input,
            ])) {
              yielded.push(item);
            }
          },
          (err) => {
            assert.ok(err instanceof hgvs.TransportError);
            assert.deepEqual(err.completed, []);
            assert.equal(err.firstUnfinished, 3);
            return true;
          },
        );
        assert.equal(yielded.length, 2);
      } finally {
        client.close();
      }
    },
  );
});

test("data keys under releases stay untouched and fields stay service names", async () => {
  const hgvs = await import("hgvs-sh");
  const customInfo = {
    ...SAMPLE_INFO,
    assemblies: [
      {
        ...SAMPLE_INFO.assemblies[0],
        sources: ["names", "clinvar", "custom_source_name"],
        releases: {
          names: "2026-12-23",
          clinvar: "2026_May",
          custom_source_name: "2026-12",
        },
      },
    ],
  };
  const customAnnotate = {
    status: "ok",
    assembly: "GRCh38",
    canonical_set: "mane",
    releases: { names: "2026-12-23" },
    input: "NM_004333.6:c.1799T>A",
    hgvs_g: "NC_000007.14:g.140753336A>T",
    names: [
      {
        transcript: "NM_004333.6",
        gene: "BRAF",
        canonical: true,
        hgvs_c: "NM_004333.6:c.1799T>A",
        protein: { prediction: "known", hgvs_p: "NP_004324.2:p.(Val600Glu)" },
      },
    ],
    names_available: 17,
  };
  await withServer(
    {
      replies: [
        { status: 200, body: customInfo },
        { status: 200, body: customAnnotate },
      ],
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url });
      try {
        const info = await client.info();
        assert.equal(info.assemblies[0].releases.custom_source_name, "2026-12");
        assert.equal("customSourceName" in info.assemblies[0].releases, false);

        await client.annotate("NM_004333.6:c.1799T>A", {
          fields: ["names.protein.hgvs_p"],
        });
        assert.deepEqual(server.calls[1].jsonBody.fields, ["names.protein.hgvs_p"]);
      } finally {
        client.close();
      }
    },
  );
});

test("protein predictions cover known, unknown, and absent with hgvsP missing when absent", async () => {
  const hgvs = await import("hgvs-sh");
  const unknownReply = loadConformance("map/protein-unknown.json");
  const spliceReply = loadConformance("map/protein-splice-site.json");
  const absentReply = loadConformance("map/protein-absent.json");
  const annotated = loadConformance("annotate/no-clinvar-match.json");
  // What an older service says about the same two.
  const olderUnknown = structuredClone(unknownReply);
  olderUnknown.protein.hgvs_p = "NP_004324.2:p.?";
  const olderAnnotated = structuredClone(annotated);
  olderAnnotated.names[0].protein = { prediction: "absent" };
  const replies = [unknownReply, olderUnknown, spliceReply, absentReply, annotated, olderAnnotated]
    .map((body) => ({ status: 200, body }));
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const unknown = await client.cToP(unknownReply.input);
      assert.equal(unknown.protein.prediction, "unknown");
      assert.equal(unknown.protein.hgvsP, "NP_004324.2:p.(Met1?)");
      for (const input of [olderUnknown.input, spliceReply.input]) {
        const unnamed = await client.cToP(input);
        assert.equal(unnamed.protein.prediction, "unknown");
        assert.equal(unnamed.protein.hgvsP, "NP_004324.2:p.?");
      }

      const absent = await client.cToP(absentReply.input);
      assert.equal(absent.protein.prediction, "absent");
      assert.equal(absent.protein.hgvsP, undefined);
      assert.equal("hgvsP" in absent.protein, false, "hgvsP must be missing when prediction is absent");
      assert.deepEqual(absent.location, { region: "intron", number: 15, total: 17 });

      const annSplice = await client.annotate("NM_004333.6:c.1860+1G>A");
      assert.equal(annSplice.canonical?.protein?.prediction, "unknown");
      assert.equal(annSplice.canonical.protein.hgvsP, "NP_004324.2:p.?");

      const annAbsent = await client.annotate("NM_004333.6:c.1860+1G>A");
      assert.equal(annAbsent.canonical?.protein?.prediction, "absent");
      assert.equal("hgvsP" in annAbsent.canonical.protein, false);
    } finally {
      client.close();
    }
  });
});

test("a refusal names the other build that fits", async () => {
  const hgvs = await import("hgvs-sh");
  const said = "You wrote A. The reference here is T.";
  const details = { expected_ref: "A", observed_ref: "T", matching_assembly: "GRCh37" };
  const replies = [{ status: 422, body: { error: { code: "reference_mismatch", message: said, details } } }];
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      await assert.rejects(client.annotate("chr7|140453136|A|T"), {
        name: "ReferenceMismatchError",
        message: `${said} It fits GRCh37. If you mean GRCh37, ask for that build.`,
        details,
      });
    } finally {
      client.close();
    }
  });
});

test("errors map to typed HgvsError subclasses and later chunk failures carry completed and firstUnfinished", async () => {
  const hgvs = await import("hgvs-sh");
  const cases = [
    [422, "invalid_input", hgvs.InvalidInputError],
    [422, "unsupported_syntax", hgvs.InvalidInputError],
    [422, "reference_mismatch", hgvs.ReferenceMismatchError],
    [404, "not_found", hgvs.NotFoundError],
    [413, "limit_exceeded", hgvs.LimitError],
    [422, "limit.indel_span", hgvs.LimitError],
    [401, "auth_required", hgvs.AuthError],
    [403, "forbidden", hgvs.AuthError],
    [429, "rate_limited", hgvs.RateLimitError],
    [500, "internal_error", hgvs.TransportError],
    [418, "some_new_code", hgvs.HgvsError],
  ];

  const replies = cases.map(([status, code]) => ({
    status,
    headers: { "X-Request-Id": `req-${code}` },
    body: {
      error: {
        code,
        message: `msg for ${code}`,
        details: { extra: code },
        docs_url: "https://hgvs.sh/docs/errors",
        new_field: { first_seen: 1 },
      },
      beside_it: [1],
    },
  }));

  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url, maxRetries: 0 });
    try {
      for (const [status, code, Cls] of cases) {
        await assert.rejects(
          () => client.parse("NC_000001.11:g.942934A>T"),
          (err) => {
            assert.ok(err instanceof Error);
            assert.ok(err instanceof hgvs.HgvsError);
            assert.ok(err instanceof Cls, `expected ${Cls.name} for ${status}/${code}, got ${err?.name}`);
            assert.equal(err.code, code);
            assert.equal(err.message, `msg for ${code}`);
            assert.equal(err.status, status);
            assert.equal(err.requestId, `req-${code}`);
            assert.equal(err.docsUrl, "https://hgvs.sh/docs/errors");
            assert.deepEqual(err.more, { beside_it: [1], error: { new_field: { first_seen: 1 } } });
            assert.equal(err.details?.extra, code);
            return true;
          },
        );
      }
    } finally {
      client.close();
    }
  });

  // Failed later chunk carries completed and 1-based firstUnfinished
  const genomic = loadConformance("parse/genomic.json");
  await withServer(
    {
      replies: [
        {
          status: 200,
          body: {
            results: [genomic, genomic],
          },
        },
        {
          status: 500,
          body: { error: { code: "internal_error", message: "chunk 2 failed" } },
        },
      ],
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url, batchSize: 2, parallel: 1, maxRetries: 0 });
      try {
        await assert.rejects(
          () =>
            client.parse([
              genomic.input,
              genomic.input,
              genomic.input,
            ]),
          (err) => {
            assert.ok(err instanceof hgvs.TransportError);
            assert.equal(err.completed?.length, 2);
            assert.equal(err.firstUnfinished, 3);
            return true;
          },
        );
      } finally {
        client.close();
      }
    },
  );
});

test("a slow call does not block timers or other event loop work", async () => {
  const hgvs = await import("hgvs-sh");
  let markReceived;
  const received = new Promise((r) => {
    markReceived = r;
  });
  let releaseServer;
  const gate = new Promise((r) => {
    releaseServer = r;
  });

  await withServer(
    {
      handler: async (call) => {
        markReceived();
        await gate;
        return conformanceHandler(call);
      },
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url, maxRetries: 0 });
      let interval;
      try {
        const pending = client.parse("NC_000001.11:g.942934A>T");
        // The server runs on this event loop, so a call that blocks it gets no answer and times out.
        const endedEarly = pending.then(() => {
          throw new Error("the call ended before the server answered");
        });
        await Promise.race([received, endedEarly]);
        const threeTicks = new Promise((r) => {
          let ticks = 0;
          interval = setInterval(() => {
            ticks += 1;
            if (ticks === 3) r();
          }, 15);
        });
        await Promise.race([threeTicks, endedEarly]);
        releaseServer();
        const res = await pending;
        assert.equal(res.hgvs, "NC_000001.11:g.942934A>T");
      } finally {
        clearInterval(interval);
        releaseServer();
        client.close();
      }
    },
  );
});

test("many slow calls use our own bounded pool so fs.readFile and dns.lookup keep working", async () => {
  const hgvs = await import("hgvs-sh");
  const totalCalls = 12; // Exceeds Node's 4-thread libuv pool AND our 8-thread pool
  let inFlight = 0;
  let peakInFlight = 0;
  let reachedPoolBound;
  const poolFilled = new Promise((r) => {
    reachedPoolBound = r;
  });
  let releaseAll;
  const gate = new Promise((r) => {
    releaseAll = r;
  });

  await withServer(
    {
      handler: async (call) => {
        inFlight += 1;
        if (inFlight > peakInFlight) peakInFlight = inFlight;
        if (inFlight >= 8) reachedPoolBound();
        await gate;
        inFlight -= 1;
        return conformanceHandler(call);
      },
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url, maxRetries: 0 });
      const pending = [];
      try {
        for (let i = 0; i < totalCalls; i += 1) {
          pending.push(client.parse(`NC_000001.11:g.${942934 + i}A>T`));
        }

        // Wait until our bounded pool is full (and excess calls are queued)
        let poolTimer;
        try {
          await Promise.race([
            poolFilled,
            new Promise((_, rej) => {
              poolTimer = setTimeout(() => rej(new Error("Pool did not fill")), 15000);
            }),
          ]);
        } finally {
          clearTimeout(poolTimer);
        }
        // Give extra moment to verify excess calls stay queued beyond the pool bound
        await new Promise((r) => setTimeout(r, 50));
        assert.equal(peakInFlight, 8, `expected bounded pool of 8 threads, saw peak ${peakInFlight}`);

        // Now exercise Node's own libuv thread pool with real file reads and DNS lookups!
        const [contents, resolved] = await Promise.all([
          fsp.readFile(fileURLToPath(import.meta.url), "utf8"),
          dns.lookup("localhost"),
        ]);
        assert.ok(contents.length > 0);
        assert.ok(resolved.address.length > 0);

        // Release the server and confirm all 12 calls (including queued 4) finish cleanly
        releaseAll();
        const results = await Promise.all(pending);
        assert.equal(results.length, totalCalls);
        for (let i = 0; i < totalCalls; i += 1) {
          assert.equal(results[i].hgvs, `NC_000001.11:g.${942934 + i}A>T`);
        }
      } finally {
        releaseAll();
        await Promise.allSettled(pending);
        client.close();
      }
    },
  );
});

test("AbortSignal rejects at once with signal.reason, stops retries/chunks, and leaves sibling calls unharmed", async () => {
  const hgvs = await import("hgvs-sh");

  // 1. Pre-aborted signal sends zero requests
  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const reason = new Error("already stopped");
      const ac = new AbortController();
      ac.abort(reason);
      await assert.rejects(
        () => client.parse("NC_000001.11:g.942934A>T", { signal: ac.signal }),
        (err) => err === reason,
      );
      assert.equal(server.calls.length, 0);
    } finally {
      client.close();
    }
  });

  // 2. Abort mid-call rejects at once, sends no retry, and does not affect sibling call on same client
  let markSlow;
  const slowArrived = new Promise((r) => {
    markSlow = r;
  });
  let releaseSlow;
  const slowGate = new Promise((r) => {
    releaseSlow = r;
  });
  await withServer(
    {
      handler: async (call) => {
        if (call.jsonBody?.variant === "NC_000001.11:g.1A>T") {
          markSlow();
          await slowGate;
          return { status: 503, body: { error: { code: "service_unavailable", message: "retry me" } } };
        }
        return conformanceHandler(call);
      },
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url, maxRetries: 2 });
      try {
        const ac = new AbortController();
        const customReason = new Error("caller aborted");
        const slowPromise = client.parse("NC_000001.11:g.1A>T", { signal: ac.signal });
        const siblingPromise = client.parse("NC_000001.11:g.942934A>T");

        await slowArrived;
        const t0 = performance.now();
        ac.abort(customReason);
        await assert.rejects(
          () => slowPromise,
          (err) => err === customReason,
        );
        const elapsed = performance.now() - t0;
        assert.ok(elapsed < 5000, `abort should reject promptly, took ${elapsed}ms`);

        const sibling = await siblingPromise;
        assert.equal(sibling.hgvs, "NC_000001.11:g.942934A>T");

        // Release stalled server response (503) and ensure NO retry is sent
        releaseSlow();
        await new Promise((r) => setTimeout(r, 200));
        const slowCalls = server.calls.filter((c) => c.jsonBody?.variant === "NC_000001.11:g.1A>T");
        assert.equal(slowCalls.length, 1, `aborted call must not retry, saw ${slowCalls.length} requests`);
      } finally {
        client.close();
      }
    },
  );

  // Rule 7 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
  // Abort with all slots occupied prevents a refill.
  for (const parallel of [1, 2]) {
    let received = 0;
    let windowStarted;
    const windowArrived = new Promise((r) => {
      windowStarted = r;
    });
    let releaseWindow;
    const windowGate = new Promise((r) => {
      releaseWindow = r;
    });
    await withServer(
      {
        handler: async (call) => {
          if (++received === parallel) windowStarted();
          await windowGate;
          return conformanceHandler(call);
        },
      },
      async (server) => {
        const client = hgvs.createClient({ url: server.url, batchSize: 1, parallel, maxRetries: 0 });
        try {
          const ac = new AbortController();
          const batchPromise = client.parse(
            [...Array(parallel).fill("NC_000001.11:g.942934A>T"), "NP_004324.2:p.(V600E)"],
            { signal: ac.signal },
          );
          await windowArrived;
          ac.abort(new Error("stop batch"));
          await assert.rejects(() => batchPromise, /stop batch/);
          releaseWindow();
          await new Promise((r) => setTimeout(r, 150));
          assert.equal(server.calls.length, parallel, "must not send another chunk after abort");
        } finally {
          client.close();
        }
      },
    );
  }
});

test("process end: pending call keeps Node alive; idle client and aborted call let Node exit", async () => {
  await withServer(
    {
      handler: async (call) => {
        if (call.jsonBody?.variant === "NC_000001.11:g.111A>T") {
          await new Promise((r) => setTimeout(r, 250));
        } else if (call.jsonBody?.variant === "NC_000001.11:g.222A>T") {
          await new Promise((r) => {
            const t = setTimeout(r, 10000);
            t.unref();
          });
        }
        return conformanceHandler(call);
      },
    },
    async (server) => {
      // 1. Idle client does NOT keep process alive
      const idleRes = await runNode([
        "--input-type=module",
        "-e",
        `
          import { createClient } from "hgvs-sh";
          const c = createClient({ url: ${JSON.stringify(server.url)} });
          const r = await c.parse("NC_000001.11:g.942934A>T");
          console.log(r.hgvs);
          // intentionally do not call c.close()
        `,
      ]);
      assert.equal(idleRes.code, 0, idleRes.stderr);
      assert.equal(idleRes.stdout.trim(), "NC_000001.11:g.942934A>T");

      // 2. Pending call DOES keep process alive until it resolves
      const pendingRes = await runNode([
        "--input-type=module",
        "-e",
        `
          import { createClient } from "hgvs-sh";
          const c = createClient({ url: ${JSON.stringify(server.url)} });
          c.parse("NC_000001.11:g.111A>T").then((r) => {
            console.log("RESOLVED:" + r.hgvs);
          });
        `,
      ]);
      assert.equal(pendingRes.code, 0, pendingRes.stderr);
      assert.equal(pendingRes.stdout.trim(), "RESOLVED:NC_000001.11:g.111A>T");

      // 3. Aborted very-slow call lets process exit right away without waiting 10s
      const abortRes = await runNode(
        [
          "--input-type=module",
          "-e",
          `
            import { createClient } from "hgvs-sh";
            const c = createClient({ url: ${JSON.stringify(server.url)}, maxRetries: 0 });
            const ac = new AbortController();
            setTimeout(() => ac.abort(new Error("bye")), 40);
            try {
              await c.parse("NC_000001.11:g.222A>T", { signal: ac.signal });
            } catch (e) {
              console.log("ABORTED:" + e.message);
            }
          `,
        ],
        process.env,
        5000,
      );
      assert.equal(abortRes.code, 0, abortRes.stderr);
      assert.equal(abortRes.stdout.trim(), "ABORTED:bye");
    },
  );
});

// Forces the cleanup, then holds the reply until the child has either ended or
// outlived it by half a second, so a lost call cannot be saved by a fast reply.
async function callThroughCleanup(call) {
  let release;
  const released = new Promise((r) => {
    release = r;
  });
  const handler = async (request) => {
    await released;
    return conformanceHandler(request);
  };
  return withServer({ handler }, async (server) => {
    const script = `
      import * as hgvs from "hgvs-sh";
      const url = process.env.HGVS_URL;
      const v = "NM_004333.6:c.1799T>A";
      const start = () => ${call};
      start().then(
        () => console.log("ANSWERED"),
        (err) => console.log("FAILED " + (err.code ?? err)),
      );
      for (let round = 0; round < 5; round += 1) {
        await new Promise((r) => setImmediate(r));
        gc();
      }
      console.log("CLEANED");
    `;
    const ended = runNode(
      ["--expose-gc", "--input-type=module", "-e", script],
      { ...process.env, HGVS_URL: server.url },
      30000,
      (stdout) => {
        if (stdout.includes("CLEANED")) setTimeout(release, 500);
      },
    ).finally(release);
    const { code, stdout, stderr } = await ended;
    const lines = stdout.split("\n").filter((line) => line && line !== "CLEANED");
    return `exit ${code}: ${lines.join(", ") || "no answer and no error"}${stderr}`;
  });
}

test("a pending call survives a memory cleanup when the program keeps no client, then lets it exit", async () => {
  const client = "hgvs.createClient({ url })";
  const operations = [
    "parse", "validate", "normalize", "search", "transcripts", "gToC", "cToG", "cToP", "annotate",
  ];
  const calls = {
    info: `${client}.info()`,
    ...Object.fromEntries(
      operations.flatMap((name) => [
        [name, `${client}.${name}(v)`],
        [`${name} list`, `${client}.${name}([v, v])`],
      ]),
    ),
    "call with a signal": `${client}.parse(v, { signal: new AbortController().signal })`,
    "Promise.all": `{
      const c = ${client};
      return Promise.all([c.info(), c.parse(v), c.annotate([v])]);
    }`,
    "module call, then configure": `{
      hgvs.configure({ url });
      const call = hgvs.parse(v);
      hgvs.configure({ url });
      return call;
    }`,
    "stream over a list": `(async () => {
      for await (const row of ${client}.annotateStream([v, v])) if (!row.ok) throw row.error;
    })()`,
    "stream over an async generator": `(async () => {
      async function* input() { yield v; yield v; }
      for await (const row of ${client}.annotateStream(input())) if (!row.ok) throw row.error;
    })()`,
    "stream read with next": `${client}.annotateStream([v]).next()`,
  };
  const expected = Object.fromEntries(Object.keys(calls).map((name) => [name, "exit 0: ANSWERED"]));
  calls["client closed during the call"] = `{
    const c = ${client};
    const call = c.parse(v);
    c.close();
    return call;
  }`;
  expected["client closed during the call"] = "exit 0: FAILED cancelled";

  const results = await Promise.all(
    Object.entries(calls).map(async ([name, call]) => [name, await callThroughCleanup(call)]),
  );
  assert.deepEqual(Object.fromEntries(results), expected);
});

test("worker_threads can each load and use the package, and terminating one harms no other", async () => {
  let releaseSlow;
  const slowGate = new Promise((r) => {
    releaseSlow = r;
  });
  let slowArrivedResolve;
  const slowArrived = new Promise((r) => {
    slowArrivedResolve = r;
  });

  await withServer(
    {
      handler: async (call) => {
        if (call.jsonBody?.variant === "NC_000001.11:g.333A>T") {
          slowArrivedResolve();
          await slowGate;
        }
        return conformanceHandler(call);
      },
    },
    async (server) => {
      const doomed = new Worker(WORKER_SCRIPT, {
        workerData: {
          url: server.url,
          mode: "slow",
          variant: "NC_000001.11:g.333A>T",
        },
      });
      const healthyA = new Worker(WORKER_SCRIPT, {
        workerData: {
          url: server.url,
          mode: "batch",
          variant: "NC_000001.11:g.942934A>T",
          count: 5,
        },
      });
      const healthyB = new Worker(WORKER_SCRIPT, {
        workerData: {
          url: server.url,
          mode: "batch",
          variant: "NP_004324.2:p.(V600E)",
          count: 5,
        },
      });

      const waitMsg = (w) =>
        new Promise((resolve, reject) => {
          w.once("message", resolve);
          w.once("error", reject);
        });
      const doomedError = new Promise((_, reject) => {
        doomed.once("error", reject);
      });

      const pA = waitMsg(healthyA);
      const pB = waitMsg(healthyB);

      try {
        // Wait until doomed worker's request is in flight, then terminate it abruptly
        await Promise.race([slowArrived, doomedError]);
        await doomed.terminate();
        releaseSlow();

        const [resA, resB] = await Promise.all([pA, pB]);

        assert.equal(resA.ok, true, JSON.stringify(resA));
        assert.equal(resA.results.length, 5);
        assert.ok(resA.results.every((v) => v === "NC_000001.11:g.942934A>T"));

        assert.equal(resB.ok, true, JSON.stringify(resB));
        assert.equal(resB.results.length, 5);
        assert.ok(resB.results.every((v) => v === "NP_004324.2:p.(Val600Glu)"));
      } finally {
        releaseSlow();
        await Promise.allSettled([doomed.terminate(), healthyA.terminate(), healthyB.terminate()]);
      }
    },
  );
});

test("every example of the README and docs/node.md executes cleanly against the loopback server", async () => {
  const blocks = ["sdk/typescript/README.md", "docs/node.md"].flatMap((page) => {
    const text = fs.readFileSync(path.join(repoRoot(), page), "utf8");
    const found = [...text.matchAll(/```(?:ts|typescript|js|javascript)\n([\s\S]*?)```/g)];
    assert.ok(found.length >= 2, `expected code examples in ${page}, found ${found.length}`);
    return found.map((m) => m[1]);
  });

  await withServer({}, async (server) => {
    for (let i = 0; i < blocks.length; i += 1) {
      const res = await runNode(
        ["--input-type=module", "-e", blocks[i]],
        { ...process.env, HGVS_URL: server.url },
      );
      assert.equal(
        res.code,
        0,
        `README example #${i} failed:\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
      );
    }
  });
});

test("the typed example runs against the loopback server", async () => {
  await withServer({}, async (server) => {
    const res = await runNode([path.join(__dirname, "../examples/typed_examples.js")], {
      ...process.env,
      HGVS_URL: server.url,
    });
    assert.equal(res.code, 0, res.stderr);
    assert.ok(server.calls.length >= 11, `expected every call to run, saw ${server.calls.length}`);
  });
});

test("annotateStream abort rejects promptly on hanging async input and cleans up without hiding errors", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 2 });
    let releaseHang;
    try {
      // 1. Async generator that never yields again: abort must reject with signal.reason within 5 seconds.
      let markHanging;
      const isHanging = new Promise((r) => {
        markHanging = r;
      });
      async function* hangingSource() {
        yield "NM_004333.6:c.1799T>A";
        markHanging();
        await new Promise((r) => {
          releaseHang = r;
        });
      }

      const ac = new AbortController();
      const reason = new Error("abort hanging stream");
      const stream = client.annotateStream(hangingSource(), { signal: ac.signal });
      const nextPromise = stream.next();
      await isHanging;
      await new Promise((r) => setTimeout(r, 15));

      const t0 = performance.now();
      ac.abort(reason);
      let hangGuard;
      try {
        await assert.rejects(
          () =>
            Promise.race([
              nextPromise,
              new Promise((_, rej) => {
                hangGuard = setTimeout(
                  () => rej(new Error("annotateStream hung waiting for iterator.return()")),
                  1500,
                );
              }),
            ]),
          (err) => err === reason,
        );
      } finally {
        clearTimeout(hangGuard);
      }
      const elapsed = performance.now() - t0;
      assert.ok(
        elapsed < 5000,
        `expected stream abort to reject within 5000ms, took ${elapsed.toFixed(1)}ms`,
      );
      assert.equal(server.calls.length, 0);

      // 2. Failing iterator.return() during abort must not mask signal.reason.
      let returnCalledOnAbort = false;
      const abortReason2 = new Error("abort with failing return");
      let releaseSecondHang;
      let markSecondHanging;
      const secondHanging = new Promise((r) => {
        markSecondHanging = r;
      });
      const failingReturnIterable = {
        [Symbol.asyncIterator]() {
          let step = 0;
          return {
            async next() {
              step += 1;
              if (step === 1) {
                return { done: false, value: "NM_004333.6:c.1799T>A" };
              }
              markSecondHanging();
              await new Promise((r) => {
                releaseSecondHang = r;
              });
              return { done: true, value: undefined };
            },
            async return() {
              returnCalledOnAbort = true;
              throw new Error("cleanup failure must be swallowed");
            },
          };
        },
      };
      const ac2 = new AbortController();
      const stream2 = client.annotateStream(failingReturnIterable, { signal: ac2.signal });
      const nextPromise2 = stream2.next();
      await secondHanging;
      await new Promise((r) => setTimeout(r, 15));
      ac2.abort(abortReason2);
      let hangGuard2;
      try {
        await assert.rejects(
          () =>
            Promise.race([
              nextPromise2,
              new Promise((_, rej) => {
                hangGuard2 = setTimeout(
                  () => rej(new Error("annotateStream hung on failing return()")),
                  1500,
                );
              }),
            ]),
          (err) => err === abortReason2,
        );
      } finally {
        clearTimeout(hangGuard2);
        if (releaseSecondHang) releaseSecondHang();
      }
      assert.equal(returnCalledOnAbort, true);

      // 3. When the input itself fails, iterator.return() must not be called (matching for-await).
      let returnCalledOnInputError = false;
      const inputErr = new Error("input stream failed");
      const failingInputIterable = {
        [Symbol.asyncIterator]() {
          return {
            async next() {
              throw inputErr;
            },
            async return() {
              returnCalledOnInputError = true;
              return { done: true, value: undefined };
            },
          };
        },
      };
      await assert.rejects(
        async () => {
          for await (const _ of client.annotateStream(failingInputIterable)) {
            // unreachable
          }
        },
        (err) => err === inputErr,
      );
      assert.equal(returnCalledOnInputError, false, "must not call return() when input itself failed");
    } finally {
      if (releaseHang) releaseHang();
      client.close();
    }
  });
});

test("all nine promise functions reject instead of throwing synchronously on bad options or bad env", async () => {
  const hgvs = await import("hgvs-sh");

  async function assertRejectsWithoutSyncThrow(label, call, checkError) {
    let promise;
    assert.doesNotThrow(
      () => {
        promise = call();
      },
      `${label} threw synchronously instead of returning a rejected promise`,
    );
    assert.ok(promise instanceof Promise, `${label} did not return a Promise`);
    await assert.rejects(() => promise, checkError);
  }

  await withServer({}, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      assert.throws(() => hgvs.createClient({ tx: "NM_001374258.1" }), /Unknown option 'tx'/);
      await assert.rejects(client.gToC("NC_000007.14:g.140753336A>T", { tx: "NM_001374258.1" }), {
        name: "TypeError",
        message: "Unknown option 'tx'. Use assembly, normalize, transcript or signal.",
      });
      const badClientCalls = [
        ["client.info", () => client.info({ signal: "not-a-signal" })],
        ["client.parse", () => client.parse("NC_000001.11:g.942934A>T", { signal: 42 })],
        ["client.validate", () => client.validate("NC_000001.11:g.942934A>T", { assembly: 38 })],
        [
          "client.normalize",
          () => client.normalize("NC_000001.11:g.12722688_12722689delTT", { assembly: 38 }),
        ],
        [
          "client.transcripts",
          () => client.transcripts("NC_000001.11:g.2000000C>T", { assembly: 38 }),
        ],
        ["client.gToC", () => client.gToC("NC_000007.14:g.140753336A>T", { assembly: 38 })],
        ["client.cToG", () => client.cToG("NM_004333.6:c.1799T>A", { assembly: 38 })],
        ["client.cToP", () => client.cToP("NM_004333.6:c.1799T>A", { assembly: 38 })],
        ["client.annotate", () => client.annotate("NM_004333.6:c.1799T>A", { assembly: 38 })],
      ];
      for (const [label, fn] of badClientCalls) {
        await assertRejectsWithoutSyncThrow(label, fn, (err) => err instanceof TypeError);
      }

      hgvs.configure({ url: server.url });
      const badModuleCalls = [
        ["hgvs.info", () => hgvs.info({ signal: "not-a-signal" })],
        ["hgvs.parse", () => hgvs.parse("NC_000001.11:g.942934A>T", { signal: 42 })],
        ["hgvs.validate", () => hgvs.validate("NC_000001.11:g.942934A>T", { assembly: 38 })],
        [
          "hgvs.normalize",
          () => hgvs.normalize("NC_000001.11:g.12722688_12722689delTT", { assembly: 38 }),
        ],
        [
          "hgvs.transcripts",
          () => hgvs.transcripts("NC_000001.11:g.2000000C>T", { assembly: 38 }),
        ],
        ["hgvs.gToC", () => hgvs.gToC("NC_000007.14:g.140753336A>T", { assembly: 38 })],
        ["hgvs.cToG", () => hgvs.cToG("NM_004333.6:c.1799T>A", { assembly: 38 })],
        ["hgvs.cToP", () => hgvs.cToP("NM_004333.6:c.1799T>A", { assembly: 38 })],
        ["hgvs.annotate", () => hgvs.annotate("NM_004333.6:c.1799T>A", { assembly: 38 })],
      ];
      for (const [label, fn] of badModuleCalls) {
        await assertRejectsWithoutSyncThrow(label, fn, (err) => err instanceof TypeError);
      }
      for (const [label, call] of [
        ["client.geneVariants", () => client.geneVariants(123)],
        ["client.annotateStream", () => client.annotateStream("NM_004333.6:c.1799T>A")],
        ["hgvs.geneVariants", () => hgvs.geneVariants("H3-3A", { unknown: true })],
        ["hgvs.annotateStream", () => hgvs.annotateStream("NM_004333.6:c.1799T>A")],
      ]) {
        let gen;
        assert.doesNotThrow(
          () => {
            gen = call();
          },
          `${label} threw synchronously instead of returning a rejecting async generator`,
        );
        await assert.rejects(() => gen.next(), (err) => err instanceof TypeError);
      }

      assert.equal(server.calls.length, 0, "bad options must reject without sending any request");

      // Bad environment setting must also reject (never throw synchronously) on all nine module functions
      const prevBatch = process.env.HGVS_BATCH_SIZE;
      hgvs.configure();
      process.env.HGVS_BATCH_SIZE = "0";
      try {
        const envCalls = [
          ["env hgvs.info", () => hgvs.info()],
          ["env hgvs.parse", () => hgvs.parse("NC_000001.11:g.942934A>T")],
          ["env hgvs.validate", () => hgvs.validate("NC_000001.11:g.942934A>T")],
          ["env hgvs.normalize", () => hgvs.normalize("NC_000001.11:g.12722688_12722689delTT")],
          ["env hgvs.transcripts", () => hgvs.transcripts("NC_000001.11:g.2000000C>T")],
          ["env hgvs.gToC", () => hgvs.gToC("NC_000007.14:g.140753336A>T")],
          ["env hgvs.cToG", () => hgvs.cToG("NM_004333.6:c.1799T>A")],
          ["env hgvs.cToP", () => hgvs.cToP("NM_004333.6:c.1799T>A")],
          ["env hgvs.annotate", () => hgvs.annotate("NM_004333.6:c.1799T>A")],
        ];
        for (const [label, fn] of envCalls) {
          await assertRejectsWithoutSyncThrow(
            label,
            fn,
            (err) => err instanceof hgvs.ConfigError && err.code === "invalid_config",
          );
        }
        // Stream/generator functions must also return an AsyncGenerator without throwing synchronously.
        for (const [label, call] of [
          ["env hgvs.geneVariants", () => hgvs.geneVariants("H3-3A")],
          ["env hgvs.annotateStream", () => hgvs.annotateStream(["NC_000001.11:g.942934A>T"])],
        ]) {
          let gen;
          assert.doesNotThrow(
            () => {
              gen = call();
            },
            `${label} threw synchronously instead of returning a rejecting async generator`,
          );
          await assert.rejects(
            () => gen.next(),
            (err) => err instanceof hgvs.ConfigError && err.code === "invalid_config",
          );
        }
      } finally {
        if (prevBatch === undefined) delete process.env.HGVS_BATCH_SIZE;
        else process.env.HGVS_BATCH_SIZE = prevBatch;
        hgvs.configure();
      }
    } finally {
      hgvs.configure();
      client.close();
    }
  });
});

test("twelve concurrent calls sharing one AbortSignal print no listener warning on Node 22", async () => {
  let arrived = 0;
  let releaseAll;
  const gate = new Promise((r) => {
    releaseAll = r;
  });
  await withServer(
    {
      handler: async (call) => {
        arrived += 1;
        if (arrived >= 8) {
          setTimeout(releaseAll, 50);
        }
        await gate;
        return conformanceHandler(call);
      },
    },
    async (server) => {
      const res = await runNode([
        "--input-type=module",
        "-e",
        `
          import assert from "node:assert/strict";
          import { createClient } from "hgvs-sh";
          const client = createClient({ url: ${JSON.stringify(server.url)}, maxRetries: 0 });
          const ac = new AbortController();
          try {
            const calls = Array.from({ length: 12 }, (_, i) =>
              client.parse(\`NC_000001.11:g.\${942934 + i}A>T\`, { signal: ac.signal })
            );
            const results = await Promise.all(calls);
            assert.equal(results.length, 12);
          } finally {
            client.close();
          }
        `,
      ]);
      assert.equal(res.code, 0, res.stderr);
      assert.equal(res.stderr.trim(), "", `unexpected stderr warning:\n${res.stderr}`);
    },
  );
});

test("info exposes per-build capabilities and refuses old or inconsistent shapes", async () => {
  const hgvs = await import("hgvs-sh");
  const oneBuild = loadConformance("info/one-build.json");
  const twoEqual = loadConformance("info/two-equal-builds.json");
  const twoBuilds = loadConformance("info/two-builds.json");

  const oldFlat = {
    version: "0.1.0",
    assemblies: ["GRCh38", "GRCh37"],
    sources: ["names", "clinvar"],
    fields: ["names.protein.hgvs_p", "clinvar.records.variant_id"],
    releases: { names: "2026-12-23", clinvar: "2026_May" },
    catalogs: ["refseq"],
    transcript_ranking: true,
    transports: ["json"],
    limits: oneBuild.limits,
  };
  const repeated = structuredClone(twoEqual);
  repeated.assemblies[1].name = "GRCh38";

  const emptyList = structuredClone(oneBuild);
  emptyList.assemblies = [];

  const missingSource = structuredClone(twoBuilds);
  missingSource.assemblies[1].fields = ["names.protein.hgvs_p", "clinvar.records.variant_id"];

  await withServer(
    {
      replies: [
        { status: 200, body: oneBuild },
        { status: 200, body: twoEqual },
        { status: 200, body: twoBuilds },
        { status: 200, body: oldFlat },
        { status: 200, body: repeated },
        { status: 200, body: emptyList },
        { status: 200, body: missingSource },
      ],
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url });
      try {
        const resOne = await client.info();
        assert.equal(resOne.assemblies.length, 1);
        assert.equal(resOne.assemblies[0].name, "GRCh38");
        assert.deepEqual(resOne.assemblies[0].sources, ["names", "clinvar"]);
        assert.equal(resOne.assemblies[0].transcriptRanking, true);

        const resEqual = await client.info();
        assert.deepEqual(
          resEqual.assemblies.map((a) => a.name),
          ["GRCh38", "GRCh37"],
        );
        assert.deepEqual(resEqual.assemblies[0].sources, resEqual.assemblies[1].sources);
        assert.equal(resEqual.assemblies[0].transcriptRanking, true);
        assert.equal(resEqual.assemblies[1].transcriptRanking, true);

        const resDiff = await client.info();
        assert.deepEqual(
          resDiff.assemblies.map((a) => a.name),
          ["GRCh38", "GRCh37"],
        );
        assert.deepEqual(resDiff.assemblies[0].sources, ["names", "clinvar"]);
        assert.equal(resDiff.assemblies[0].transcriptRanking, true);
        assert.deepEqual(resDiff.assemblies[1].sources, ["names"]);
        assert.deepEqual(resDiff.assemblies[1].fields, ["names.protein.hgvs_p"]);
        assert.deepEqual(resDiff.assemblies[1].releases, { names: "2026-12-23" });
        assert.equal(resDiff.assemblies[1].transcriptRanking, false);

        for (const label of ["oldFlat", "repeated", "emptyList", "missingSource"]) {
          await assert.rejects(
            () => client.info(),
            (err) => err instanceof hgvs.TransportError && err.code === "invalid_response",
            `expected invalid_response for ${label}`,
          );
        }
      } finally {
        client.close();
      }
    },
  );
});

test("annotate and info carry consequence, soTerms and maxTranscripts when sent", async () => {
  const hgvs = await import("hgvs-sh");
  const replies = [
    "annotate/consequence",
    "annotate/consequence-batch",
    // Nobody can predict this protein, so the service leaves both fields out.
    "annotate/protein-refused",
    "info/max-transcripts",
    "info/one-build",
  ].map((name) => ({ body: loadConformance(name + ".json") }));
  const [single, batch, without] = replies.map((reply) => reply.body);
  const fields = ["names"];
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const result = await client.annotate(single.input, { fields });
      assert.deepEqual(
        result.names.map((row) => [row.consequence, row.soTerms]),
        single.names.map((row) => [row.consequence, row.so_terms]),
      );
      const rows = await client.annotate(batch.results.map((row) => row.input), { fields });
      assert.deepEqual(
        rows.map((row) => [row.canonical.consequence, row.canonical.soTerms]),
        [
          ["missense", ["SO:0001583"]],
          ["splice_donor", ["SO:0001575"]],
          ["start_codon", []],
        ],
      );
      const plain = await client.annotate(without.input, { fields });
      assert.equal("consequence" in plain.names[0], false);
      assert.equal("soTerms" in plain.names[0], false);
      assert.equal((await client.info()).limits.maxTranscripts, 100);
      assert.equal("maxTranscripts" in (await client.info()).limits, false);
    } finally {
      client.close();
    }
  });
});

test("annotate carries ClinVar conditions and submissions only when named", async () => {
  const hgvs = await import("hgvs-sh");
  const fields = ["clinvar.records.conditions", "clinvar.records.submissions"];
  const [single, batch, plain] = ["clinvar-evidence", "clinvar-evidence-batch", "clinvar-only"].map(
    (name) => loadConformance(`annotate/${name}.json`),
  );
  const typed = (record) => ({
    variantId: record.variant_id,
    conditions: record.conditions,
    submissions: record.submissions.map((row) => ({
      ...row,
      classifications: row.classifications.map(({ review_status, assertion_type, clinical_significance, ...rest }) => ({
        ...rest,
        ...(review_status === undefined ? {} : { reviewStatus: review_status }),
        ...(assertion_type === undefined ? {} : { assertionType: assertion_type }),
        ...(clinical_significance === undefined ? {} : { clinicalSignificance: clinical_significance }),
      })),
    })),
  });
  const replies = [single, batch, plain].map((body) => ({ body }));
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const result = await client.annotate(single.input, { fields });
      assert.deepEqual(result.clinvar.records, single.clinvar.records.map(typed));
      const rows = await client.annotate(batch.results.map((row) => row.input), { fields });
      assert.deepEqual(
        rows.map((row) => row.clinvar.records),
        batch.results.map((row) => row.clinvar.records?.map(typed)),
      );
      assert.equal(rows[1].clinvar.records[1].submissions[0].submitter, null);
      const without = await client.annotate(plain.input, { fields: ["clinvar"] });
      assert.equal("conditions" in without.clinvar.records[0], false);
      assert.equal("submissions" in without.clinvar.records[0], false);
    } finally {
      client.close();
    }
  });
});

test("annotate keeps gnomAD's four answers apart", async () => {
  const hgvs = await import("hgvs-sh");
  const [single, batch, plain] = ["gnomad", "gnomad-batch", "clinvar-only"].map((name) =>
    loadConformance(`annotate/${name}.json`),
  );
  const group = ({ allele_count, allele_number, ...rest }) => ({
    alleleCount: allele_count,
    alleleNumber: allele_number,
    ...rest,
  });
  const typed = ({ highest, groups, ...counts }) => ({
    ...("allele_count" in counts ? group(counts) : counts),
    ...(highest === undefined ? {} : { highest: highest && group(highest) }),
    ...(groups === undefined ? {} : { groups: groups.map(group) }),
  });
  const replies = [single, batch, plain].map((body) => ({ body }));
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const result = await client.annotate(single.input, { fields: ["gnomad"] });
      assert.deepEqual(result.gnomad, typed(single.gnomad));
      assert.equal(result.gnomad.highest.group, "nfe");
      assert.equal("hemizygotes" in result.gnomad, false);
      const inputs = batch.results.map((row) => row.input);
      const rows = await client.annotate(inputs, { fields: ["gnomad"] });
      assert.deepEqual(
        rows.map((row) => row.gnomad),
        batch.results.map((row) => typed(row.gnomad)),
      );
      assert.equal(rows[0].gnomad.highest, null);
      assert.deepEqual(rows[1].gnomad, { status: "not_seen" });
      assert.equal(rows[3].gnomad.hemizygotes, 206);
      const without = await client.annotate(plain.input, { fields: ["clinvar"] });
      assert.equal("gnomad" in without, false);
    } finally {
      client.close();
    }
  });
});

function applyMutation(root, op, segs, value) {
  if (op === "none") return root;
  let cursor = root;
  for (let i = 0; i < segs.length - 1; i += 1) {
    cursor = cursor[segs[i]];
  }
  const last = segs[segs.length - 1];
  if (op === "set") {
    cursor[last] = value;
  } else if (op === "delete") {
    delete cursor[last];
  } else {
    throw new Error(`Unsupported mutation op: ${op}`);
  }
  return root;
}

test("one-call annotate reads the shared records and exposes chosenVersion and a canonical helper", async () => {
  const hgvs = await import("hgvs-sh");
  const oneGene = loadConformance("annotate/one-gene.json");
  const twoGenes = loadConformance("annotate/two-genes.json");
  const noCanonical = loadConformance("annotate/no-canonical.json");
  const allTx = loadConformance("annotate/all-transcripts.json");
  const unplaced = loadConformance("annotate/unplaced-row.json");
  const proteinRefused = loadConformance("annotate/protein-refused.json");
  const noClinvar = loadConformance("annotate/no-clinvar-match.json");
  const namesOnly = loadConformance("annotate/names-only.json");
  const clinvarOnly = loadConformance("annotate/clinvar-only.json");
  const deepPath = loadConformance("annotate/deep-path.json");
  const chosenVer = loadConformance("annotate/chosen-version.json");
  const nonOverlap = loadConformance("annotate/non-overlapping-list.json");
  const mixedBatch = loadConformance("annotate/mixed-batch.json");

  await withServer(
    {
      replies: [
        { status: 200, body: oneGene },
        { status: 200, body: twoGenes },
        { status: 200, body: noCanonical },
        { status: 200, body: allTx },
        { status: 200, body: unplaced },
        { status: 200, body: proteinRefused },
        { status: 200, body: noClinvar },
        { status: 200, body: namesOnly },
        { status: 200, body: clinvarOnly },
        { status: 200, body: deepPath },
        { status: 200, body: chosenVer },
        { status: 200, body: nonOverlap },
        { status: 200, body: mixedBatch },
      ],
    },
    async (server) => {
      const client = hgvs.createClient({ url: server.url });
      try {
        const r1 = await client.annotate("chr7|140753336|A|T");
        assert.equal(r1.canonical?.transcript, "NM_004333.6");
        assert.equal(r1.canonical, r1.names?.[0]);
        assert.equal(r1.canonical.maneEnsembl, "ENST00000646891.2");
        assert.equal(Number.isInteger(r1.clinvar?.records?.[0]?.variantId), true);
        assert.equal(r1.clinvar?.records?.[0]?.variantId, 13961);

        const r2 = await client.annotate("NC_000001.11:g.1000000A>G");
        assert.equal(r2.canonical, undefined);
        assert.equal("canonical" in r2, false);

        const r3 = await client.annotate("NC_000015.10:g.23363682T>C");
        assert.equal(r3.canonical, undefined);
        assert.equal(r3.names?.length, 3);
        assert.equal(r3.names?.every((row) => row.canonical === false), true);
        assert.deepEqual(r3.genesWithoutCanonical, ["GOLGA8S"]);

        const r4 = await client.annotate("NC_000013.11:g.32340301del", { transcripts: "all" });
        assert.equal(r4.names?.length, 2);
        assert.equal(r4.canonical?.transcript, "NM_000059.4");

        const r5 = await client.annotate("chr7|140753336|A|T", {
          transcripts: ["NM_004333.6", "NM_900000003.1"],
        });
        assert.equal(r5.names?.[1]?.hgvsC, undefined);
        assert.equal(r5.names?.[1]?.error?.code, "placement_failed");

        const rRef = await client.annotate("NC_000009.12:g.133257521T>C", { fields: ["names"] });
        assert.equal(rRef.names?.[0]?.protein?.prediction, "refused");
        assert.equal(rRef.names?.[0]?.protein?.hgvsP, undefined);
        assert.equal(rRef.names?.[0]?.protein?.error?.code, "other_bases");
        assert.match(rRef.names?.[0]?.protein?.error?.message, /more or fewer bases/);

        const r6 = await client.annotate("NM_004333.6:c.1860+1G>A");
        assert.equal(r6.clinvar?.status, "no_match");

        const r7 = await client.annotate("chr7|140753336|A|T", { fields: ["names"] });
        assert.equal(r7.clinvar, undefined);
        assert.equal("clinvar" in r7, false);

        const r8 = await client.annotate("chr7|140753336|A|T", { fields: ["clinvar"] });
        assert.equal(r8.names, undefined);
        assert.equal(r8.namesAvailable, undefined);
        assert.equal(r8.canonicalSet, undefined);

        const r9 = await client.annotate("chr7|140753336|A|T", {
          fields: ["names.gene", "clinvar.records.classifications.kind"],
        });
        assert.equal(r9.canonical?.catalog, undefined);
        assert.equal(r9.canonical?.strand, undefined);

        const r10 = await client.annotate("NC_000013.11:g.32340301del");
        assert.equal(r10.canonical?.transcript, "NM_000059.3");
        assert.equal(r10.canonical?.chosenVersion, "NM_000059.4");

        const r11 = await client.annotate("NC_000001.11:g.2577208A>T", {
          transcripts: ["NR_121638.1", "NM_004333.6"],
          fields: ["names"],
        });
        assert.equal(r11.names?.length, 2);
        assert.equal(r11.namesAvailable, 1);
        assert.deepEqual(r11.genesWithoutCanonical, ["LOC100996583"]);

        const r12 = await client.annotate([
          "chr7|140753336|A|T",
          "NC_000001.11:g.942934A>T",
        ]);
        assert.equal(r12.length, 2);
        assert.equal(r12[0].ok, true);
        assert.deepEqual(
          r12[0].clinvar?.records?.[0]?.classifications?.map((c) => [c.kind, c.text]),
          [
            ["germline", "Conflicting classifications of pathogenicity"],
            ["somatic_clinical_impact", "Tier I - Strong"],
            ["oncogenicity", "Oncogenic"],
          ],
        );
        assert.equal(r12[1].ok, false);
        assert.equal(r12[1].error.code, "reference_mismatch");
      } finally {
        client.close();
      }
    },
  );
});

test("all operations reject the shared malformed replies", async () => {
  const hgvs = await import("hgvs-sh");
  const refusals = loadConformance("annotate/refusals.json");
  assert.ok(Array.isArray(refusals) && refusals.length > 0);
  const badReplies = refusals.map((entry) => ({
    status: 200,
    body: applyMutation(
      loadConformance(entry.fixture.includes("/") ? entry.fixture : `annotate/${entry.fixture}`),
      entry.op,
      entry.path ?? [],
      entry.value,
    ),
  }));
  await withServer({ replies: badReplies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      for (const entry of refusals) {
        const { variant, variants, ...opts } = entry.request;
        const method = { "g-to-c": "gToC", "c-to-g": "cToG", "c-to-p": "cToP" }[entry.operation]
          ?? entry.operation ?? "annotate";
        await assert.rejects(
          () => client[method](variants ?? variant, opts),
          (err) => err instanceof hgvs.TransportError && err.code === "invalid_response",
          `expected invalid_response for ${entry.name}`,
        );
      }
    } finally {
      client.close();
    }
  });
});

function ask(client, entry) {
  const { variant, variants, ...opts } = entry.request;
  if (entry.operation === "info") return client.info();
  const method = { "g-to-c": "gToC", "c-to-g": "cToG", "c-to-p": "cToP" }[entry.operation]
    ?? entry.operation;
  return client[method](variants ?? variant, opts);
}

function goodAndChanged(table) {
  return table.flatMap((entry) => [
    { status: 200, body: loadConformance(entry.fixture) },
    {
      status: 200,
      body: applyMutation(loadConformance(entry.fixture), entry.op ?? "set", entry.path, entry.value),
    },
  ]);
}

/** The good answer with the added field in `more` of the part where the service put it. */
function withTheField(good, entry) {
  const camel = (name) => name.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());
  const put = (answer, path) => {
    const part = path.slice(0, -1).reduce((at, name) => at[typeof name === "number" ? name : camel(name)], answer);
    // The parts of the data that have a release are data, like the names of a map.
    if (path.at(-2) === "releases") part[path.at(-1)] = entry.value;
    else part.more = { [path.at(-1)]: entry.value };
  };
  const expected = structuredClone(good);
  if (!Array.isArray(expected)) put(expected, entry.path);
  else if (entry.path[0] === "results") put(expected[entry.path[1]], entry.path.slice(2));
  // Each answer of a list has what stands beside the list, in an object of its own.
  else if (entry.path.length === 1) for (const row of expected) row.more = { envelope: { [entry.path[0]]: entry.value } };
  else for (const row of expected) if (row.ok) put(row, entry.path);
  return expected;
}

test("an added field is in the answer and changes nothing else", async () => {
  const hgvs = await import("hgvs-sh");
  const table = loadConformance("additions/extra-fields.json");
  assert.ok(table.length > 0);
  await withServer({ replies: goodAndChanged(table) }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const wrong = [];
      for (const entry of table) {
        const good = await ask(client, entry);
        const newer = await ask(client, entry).catch((err) => err);
        if (!isDeepStrictEqual(newer, withTheField(good, entry))) wrong.push(entry.name);
      }
      assert.deepEqual(wrong, []);
    } finally {
      client.close();
    }
  });
});

test("an unfamiliar value fails only its own row", async () => {
  const hgvs = await import("hgvs-sh");
  const table = loadConformance("additions/unknown-values.json");
  assert.ok(table.length > 0);
  await withServer({ replies: goodAndChanged(table) }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      for (const entry of table) {
        const { name, row, message } = entry;
        const expected = await ask(client, entry);
        if (row === undefined) {
          await assert.rejects(
            () => ask(client, entry),
            (err) =>
              err instanceof hgvs.TransportError &&
              err.code === "invalid_response" &&
              err.message === message,
            name,
          );
          continue;
        }
        const rows = await ask(client, entry);
        expected[row] = {
          ok: false,
          status: "error",
          input: entry.request.variants[row],
          error: { code: "invalid_response", message },
        };
        assert.deepEqual(rows, expected, name);
      }
    } finally {
      client.close();
    }
  });
});

test("an unversioned transcript is refused before sending any request", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({ replies: [] }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      await assert.rejects(
        () => client.annotate("chr7|140753336|A|T", { transcripts: ["NM_004333"] }),
        (err) =>
          err instanceof hgvs.ConfigError &&
          err.code === "invalid_config" &&
          err.message === "Give each transcript with its version, such as NM_004333.6.",
      );
      assert.equal(server.calls.length, 0);
    } finally {
      client.close();
    }
  });
});

test("each operation reads a mixed batch with shared metadata and flat rows", async () => {
  const hgvs = await import("hgvs-sh");
  const cases = [
    ["parse", "parse/mixed-batch", (row) => row.hgvs, "NC_000001.11:g.942934A>T"],
    ["validate", "validate/mixed-batch", (row) => row.referenceOk, false],
    ["normalize", "normalize/mixed-batch", (row) => row.hgvsG, "NC_000001.11:g.12722695_12722696del"],
    ["transcripts", "transcripts/mixed-batch", (row) => row.canonical.gene, "CFAP74"],
    ["gToC", "map/to-transcript-batch", (row) => row.hgvsC, "NM_004333.6:c.1799T>A"],
    ["cToG", "map/to-genome-batch", (row) => row.alleleKey.chrom, "7"],
    ["cToP", "map/protein-batch", (row) => row.protein.hgvsP, "NP_004324.2:p.(Val600Glu)"],
  ];
  const replies = cases.map(([, name]) => ({ body: loadConformance(name + ".json") }));
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      for (const [i, [method, , read, expected]] of cases.entries()) {
        const { body } = replies[i];
        const rows = await client[method](body.results.map((r) => r.input));
        assert.equal(rows.length, 2);
        assert.equal(rows[0].ok, true);
        assert.equal(read(rows[0]), expected);
        assert.equal(rows[0].assembly, body.assembly);
        assert.deepEqual(rows[0].releases, body.releases);
        assert.equal(rows[0].canonicalSet, body.canonical_set);
        assert.equal(rows[1].ok, false);
        assert.equal(rows[1].input, body.results[1].input);
        assert.equal(rows[1].error.code, body.results[1].error.code);
      }
      assert.equal(server.calls.length, cases.length);
    } finally {
      client.close();
    }
  });
});

test("noncoding, mitochondrial and paired MANE names use the record fields", async () => {
  const hgvs = await import("hgvs-sh");
  const replies = ["map/to-transcript-noncoding", "normalize/mitochondrial", "annotate/mane-partner", "annotate/mane-plus-clinical"]
    .map((name) => ({ body: loadConformance(name + ".json") }));
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const noncoding = await client.gToC(replies[0].body.input, { transcript: "NR_038843.1" });
      assert.equal(noncoding.hgvsC, "NR_038843.1:n.1646T>C");
      const mito = await client.normalize(replies[1].body.input);
      assert.equal(mito.hgvsG, "NC_012920.1:m.3243A>G");
      assert.equal(mito.alleleKey.chrom, "MT");
      const partner = await client.annotate(replies[2].body.input, { fields: ["names.mane_ensembl"] });
      assert.equal(partner.canonical.maneEnsembl, "ENST00000646891.2");
      assert.equal("label" in partner.canonical, false);
      const clinical = await client.annotate(replies[3].body.input, { transcripts: ["NM_001374258.1"] });
      assert.equal(clinical.names[0].label, "mane_plus_clinical");
      assert.equal(clinical.names[0].maneEnsembl, "ENST00000644969.2");
    } finally {
      client.close();
    }
  });
});

// Rules 1, 3 and 4 of `docs/decisions/how-does-a-batch-keep-several-requests-going.md`.
// The parse loopback echoes synthetic labels.
test("parallel limits open requests and preserves input order", async () => {
  const hgvs = await import("hgvs-sh");
  let active = 0;
  let peak = 0;
  let markSecondDone;
  const secondDone = new Promise((r) => {
    markSecondDone = r;
  });
  await withServer({
    handler: async (call) => {
      const [variant] = call.jsonBody.variants;
      peak = Math.max(peak, ++active);
      // The first answer waits for the second, however late the second request arrives.
      if (variant === "a") await secondDone;
      await new Promise((done) => setTimeout(done, 50));
      if (variant === "b") markSecondDone();
      active--;
      return conformanceHandler(call);
    },
  }, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 1, parallel: 2, maxRetries: 0 });
    try {
      const inputs = ["a", "b", "c", "a"];
      assert.deepEqual((await client.parse(inputs)).map((row) => row.input), inputs);
      assert.equal(peak, 2);
    } finally {
      client.close();
    }
  });
});

// The same decision, for a list and for a stream read in windows.
const withLimit = (limit) => ({
  handler: (call) => call.path === "/info"
    ? { status: 200, body: { limits: { max_batch_size: limit } } }
    : conformanceHandler(call),
});

test("long batches fill requests up to the service's limit", async () => {
  const hgvs = await import("hgvs-sh");
  const inputs = Array.from({ length: 1100 }, (_, n) => `v${n}`);
  for (const lookUp of [
    (client) => client.annotate(inputs),
    (client) => Array.fromAsync(client.annotateStream(inputs)),
  ]) {
    await withServer(withLimit(500), async (server) => {
      const client = hgvs.createClient({ url: server.url });
      try {
        assert.deepEqual((await lookUp(client)).map((row) => row.input), inputs);
        const sizes = server.calls
          .filter((call) => call.path !== "/info")
          .map((call) => call.jsonBody.variants.length);
        assert.equal(Math.max(...sizes), 500);
        assert.equal(sizes.reduce((sum, size) => sum + size), 1100);
        assert.equal(server.calls.length - sizes.length, 1);
      } finally {
        client.close();
      }
    });
  }
});

// The same decision. This service answers the first ten rows of each request.
test("rows that had no room are sent again", async () => {
  const hgvs = await import("hgvs-sh");
  const inputs = Array.from({ length: 60 }, (_, n) => `v${n}`);
  const error = {
    code: "limit_exceeded",
    message: "No room",
    details: { dimension: "max_reply_bytes", limit: 8000000 },
  };
  await withServer({
    handler: (call) => {
      const reply = conformanceHandler(call);
      if (call.path === "/info") return reply;
      const results = reply.body.results
        .map((row, n) => n < 10 ? row : { status: "error", input: row.input, error });
      return { ...reply, body: { ...reply.body, results } };
    },
  }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    const once = hgvs.createClient({ url: server.url, maxRetries: 0 });
    try {
      assert.deepEqual((await client.parse(inputs)).map((row) => row.hgvs), inputs);
      const refused = (await once.parse(inputs.slice(0, 25))).filter((row) => row.status === "error");
      assert.deepEqual(refused.map((row) => row.input), inputs.slice(10, 25));
    } finally {
      client.close();
      once.close();
    }
  });
});

test("a slow stream gives its answers within a quarter second of before", async (t) => {
  const hgvs = await import("hgvs-sh");
  let clock = 0;
  for (const [gap, before] of [[10, 1000], [20, 2000], [100, 10000]]) {
    for (const limit of [25, 1000]) {
      await withServer(withLimit(limit), async (server) => {
        const client = hgvs.createClient({ url: server.url });
        // The client already knows the limit, so a window could hold many rows.
        await client.annotate(Array.from({ length: 200 }, (_, n) => `v${n}`));
        // The input alone moves the clock.
        const now = t.mock.method(performance, "now", () => clock);
        try {
          const arrived = [];
          async function* slowly() {
            for (let n = 0; n < 1000; n += 1) {
              clock += gap;
              arrived.push(clock);
              yield `v${n}`;
            }
          }
          let rows = 0;
          let longest = 0;
          for await (const _ of client.annotateStream(slowly())) {
            longest = Math.max(longest, clock - arrived[rows]);
            rows += 1;
          }
          assert.equal(rows, 1000);
          assert.ok(longest <= Math.min(before, 250 + gap), `a row every ${gap} ms: ${longest} ms`);
        } finally {
          now.mock.restore();
          client.close();
        }
      });
    }
  }
});

test("an unsupported system gets a sentence that says what to use instead", () => {
  // Node asks its own `process` what the system is, so this is what a person on FreeBSD would see.
  const code = `Object.defineProperty(process, "platform", { value: "freebsd" });
    import("hgvs-sh").catch((error) => console.log(error.message));`;
  const said = spawnSync(process.execPath, ["--input-type=module", "-e", code], { encoding: "utf8" });
  assert.equal(
    said.stdout,
    `hgvs-sh doesn't support this system (freebsd-${process.arch}). Use macOS 11 or later, or Linux with glibc 2.28 or later, on x64 or arm64, or Windows on x64. Use Debian instead of Alpine.\n`,
    said.stderr,
  );
});

test("invalid HGVS_FORMAT in the environment is ignored by the package", async () => {
  const hgvs = await import("hgvs-sh");
  const prev = process.env.HGVS_FORMAT;
  process.env.HGVS_FORMAT = "xml";
  try {
    await withServer({}, async (server) => {
      const client = hgvs.createClient({ url: server.url });
      try {
        const res = await client.parse("NC_000001.11:g.942934A>T");
        assert.equal(res.input, "NC_000001.11:g.942934A>T");
      } finally {
        client.close();
      }
    });
  } finally {
    if (prev === undefined) delete process.env.HGVS_FORMAT;
    else process.env.HGVS_FORMAT = prev;
  }
});

test("oversized batch reply advises batchSize instead of --batch-size", async () => {
  const hgvs = await import("hgvs-sh");
  const oversized = '{"results":[]}' + " ".repeat(8 * 1024 * 1024 + 512);
  await withServer({ replies: [{ status: 200, body: oversized }] }, async (server) => {
    const client = hgvs.createClient({ url: server.url, batchSize: 2, maxRetries: 0 });
    try {
      await assert.rejects(client.parse(["one", "two"]), (err) => {
        assert.ok(err instanceof hgvs.LimitError);
        assert.equal(err.code, "response_too_large");
        assert.match(err.message, /Send fewer variants at once/);
        assert.match(err.message, /batchSize/);
        assert.doesNotMatch(err.message, /--batch-size/);
        return true;
      });
    } finally {
      client.close();
    }
  });
});

test("shared transport and compression cases match exact error classes", async () => {
  const hgvs = await import("hgvs-sh");
  const table = loadConformance("transport/cases.json");
  const classes = { transport: hgvs.TransportError, limit: hgvs.LimitError };

  for (const item of table.cases) {
    const timeoutMs = item.timeout_ms ?? 5000;
    const checkError = (err) => {
      assert.equal(err?.constructor, classes[item.error], `${item.name}: got ${err?.constructor?.name}`);
      assert.equal(err.code, item.code, item.name);
      assert.equal(err.status ?? null, item.status, item.name);
      assert.equal(err.requestId ?? null, item.request_id, item.name);
      return true;
    };

    if (item.kind === "no_connection") {
      const dead = new LoopbackServer();
      await dead.start();
      const deadUrl = dead.url;
      await dead.close();
      const client = hgvs.createClient({ url: deadUrl, maxRetries: 0, timeoutMs });
      try {
        await assert.rejects(() => client.parse(table.input), checkError);
      } finally {
        client.close();
      }
      continue;
    }

    let release;
    const held = new Promise((r) => (release = r));
    await withServer(
      {
        handler: async () => {
          if (item.kind === "timeout") {
            await held;
            return { status: 200, body: {} };
          }
          if (item.kind === "too_large") {
            return {
              status: 200,
              headers: { "X-Request-Id": item.request_id_sent },
              body: '{"status":"ok"}' + " ".repeat(item.pad_bytes),
            };
          }
          if (item.kind === "raw_http") return { rawHttp: item.raw_http };
          if (item.kind === "redirect") {
            return {
              status: item.status_sent,
              headers: { Location: "/other", "X-Request-Id": item.request_id_sent },
              body: "",
            };
          }
          if (item.kind === "gzip") {
            const raw = fs.readFileSync(path.join(repoRoot(), "conformance", item.fixture));
            return { status: 200, headers: { "Content-Encoding": "gzip" }, body: gzipSync(raw) };
          }
          if (item.kind === "gzip_too_large") {
            const raw = Buffer.from('{"status":"ok"}' + " ".repeat(item.pad_bytes));
            return {
              status: 200,
              headers: { "Content-Encoding": "gzip", "X-Request-Id": item.request_id_sent },
              body: gzipSync(raw),
            };
          }
          throw new Error(`Unknown transport case kind: ${item.kind}`);
        },
      },
      async (server) => {
        const client = hgvs.createClient({ url: server.url, maxRetries: 0, timeoutMs });
        try {
          if (item.fixture) {
            const expected = loadConformance(item.fixture);
            const got = await client.parse(table.input);
            assert.deepEqual(got, { ok: true, ...expected }, item.name);
          } else {
            await assert.rejects(() => client.parse(table.input), checkError);
            if (item.kind === "raw_http" || item.kind === "redirect") {
              assert.equal(server.calls.length, 1, `${item.name} must not retry or follow`);
            }
          }
        } finally {
          release();
          client.close();
        }
      },
    );
  }
});

test("inspect and errors never leak an API key or URL credentials", async () => {
  const hgvs = await import("hgvs-sh");
  const { inspect } = await import("node:util");
  const key = "invented-key-for-this-test";
  const pw = "SecretPass7c3d";
  const halfA = "SecretP";
  const halfB = "Pass7c3d";
  const credUrl = `https://user:${key}@example.com/api?token=${key}#frag=${key}`;
  const hostileUrls = [
    credUrl,
    `https://user:${pw}?rest@host`,
    `https://user:${pw}#rest@host`,
    `https://user:${halfA}/${halfB}@host`,
    `https://user:${pw}`,
    `user:${pw}@host`,
    `https://example.com/${pw}@host`,
  ];
  const secrets = [key, pw, halfA, halfB, "user:"];

  assert.throws(
    () => hgvs.createClient({ apiKey: key }),
    (err) => {
      const shown = `${String(err)}\n${inspect(err)}`;
      assert.ok(err instanceof hgvs.ConfigError, shown);
      assert.ok(!shown.includes(key), `key leaked: ${shown}`);
      return true;
    },
  );

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "hgvs-hostile-url-"));
  try {
    for (const [idx, badUrl] of hostileUrls.entries()) {
      const cfg = path.join(dir, `bad-${idx}.toml`);
      fs.writeFileSync(cfg, `url = "${badUrl}"\n`, "utf8");
      for (const opts of [{ url: badUrl }, { config: cfg }]) {
        assert.throws(
          () => hgvs.createClient(opts),
          (err) => {
            const shown = `${String(err)}\n${inspect(err)}`;
            assert.ok(err instanceof hgvs.ConfigError, `${badUrl}: ${shown}`);
            assert.equal(err.code, "invalid_url", `${badUrl}: ${shown}`);
            assert.ok(!shown.includes(badUrl), `url echoed: ${shown}`);
            for (const secret of secrets) {
              assert.ok(!shown.includes(secret), `${secret} leaked: ${shown}`);
            }
            return true;
          },
        );
      }
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }

  const client = hgvs.createClient({ url: "http://127.0.0.1:1" });
  try {
    const shown = `${String(client)}\n${inspect(client)}`;
    for (const secret of secrets) {
      assert.ok(!shown.includes(secret), `${secret} leaked: ${shown}`);
    }
  } finally {
    client.close();
  }
});
