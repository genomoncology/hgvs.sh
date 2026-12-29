// A gene's totals and all its variants, on the recorded replies of a real service.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";

import { addEverywhere, conformanceHandler, loadConformance, newFields, withServer, withoutNew } from "./server.mjs";

const { replies } = loadConformance("gene/replies.json");

const camel = (name) => name.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());

/** The service's answer with this package's names. A field that is new stays in `more` as it came. */
function renamed(value, inside = "") {
  if (Array.isArray(value)) return value.map((item) => renamed(item, inside));
  if (value === null || typeof value !== "object" || inside === "releases") return value;
  const [known, more] = withoutNew(value);
  const fields = Object.entries(known).map(([key, item]) => [camel(key), renamed(item, key)]);
  return { ...Object.fromEntries(fields), ...more };
}

/** The rows of the recorded pages, with what the gene says for all of them. */
function expected(typed, build) {
  const totals = replies[`/gene/${typed}?assembly=${build}`].reply;
  const { gene, assembly, canonical_set, releases } = totals;
  const rows = [];
  for (let page = 1; page <= totals.pages; page += 1) {
    rows.push(...replies[`/gene/${typed}/variants/${page}?assembly=${build}`].reply.rows);
  }
  return rows.map((row) => ({ ...row, input: typed, gene, assembly, canonical_set, releases }));
}

const secondPage = (instead) => (call) => {
  const said = conformanceHandler(call);
  return call.path.includes("/variants/2?") ? instead(structuredClone(said.body)) : said;
};

async function withClient(server, options, use) {
  const hgvs = await import("hgvs-sh");
  await withServer(server, async ({ url }) => {
    const client = hgvs.createClient({ url, ...options });
    try {
      await use(client, hgvs, url);
    } finally {
      client.close();
    }
  });
}

test("every recorded gene comes through", async () => {
  await withClient({ handler: conformanceHandler }, {}, async (client, hgvs) => {
    for (const [path, { http_status, reply }] of Object.entries(replies)) {
      const [, gene, assembly] = /^\/gene\/([^/]+)\?assembly=(.+)$/.exec(path) ?? [];
      if (!gene) continue;
      if (http_status === 200) {
        assert.deepEqual(await client.gene(gene, { assembly }), { ok: true, ...renamed(reply), input: gene }, path);
      } else {
        await assert.rejects(client.gene(gene, { assembly }), (error) => {
          assert.ok(error instanceof hgvs.NotFoundError);
          assert.equal(error.code, "gene_not_found");
          return true;
        });
      }
    }
  });
});

test("all variants come in order, each once", async () => {
  await withClient({ handler: conformanceHandler }, {}, async (_client, hgvs, url) => {
    hgvs.configure({ url });
    const genes = [["H3-3A", "GRCh38"], ["ASMT", "GRCh38"], ["H4-16", "GRCh38"], ["CRLF2", "GRCh37"], ["OR4F29", "GRCh38"]];
    for (const [gene, assembly] of genes) {
      const found = [];
      for await (const variant of hgvs.geneVariants(gene, { assembly })) found.push(variant);
      assert.deepEqual(found, renamed(expected(gene, assembly)), gene);
    }
    const { tumor } = await hgvs.gene("H3-3A");
    assert.equal(hgvs.geneCountSummary(tumor.counts[0]), "Tier I - Strong, for diagnosis (4)");
    const [tier] = tumor.top[0].clinvar.classifications.filter(({ kind }) => kind === "somatic_clinical_impact");
    assert.equal(hgvs.classificationSummary(tier), "Tier I - Strong, for diagnosis (2)");
  });
});

test("a list that breaks off throws and says how far it got", async () => {
  const newRelease = (page) => {
    page.releases.clinvar = "2026_June";
    return { status: 200, body: page };
  };
  const failed = () => ({ status: 500, body: { error: { code: "internal", message: "The service failed." } } });
  for (const [instead, code] of [[newRelease, "list_changed"], [failed, "internal"]]) {
    await withClient({ handler: secondPage(instead) }, { maxRetries: 0 }, async (client, hgvs) => {
      const found = [];
      await assert.rejects(
        async () => {
          for await (const variant of client.geneVariants("ASMT")) found.push(variant);
        },
        (error) => {
          assert.ok(error instanceof hgvs.TransportError);
          assert.equal(error.code, code);
          assert.match(error.message, /Stopped after 100 of 109 variants of ASMT\.$/);
          assert.deepEqual([error.completed, error.firstUnfinished], [[], 101]);
          return true;
        },
      );
      assert.deepEqual(found, renamed(expected("ASMT", "GRCh38").slice(0, 100)));
    });
  }
});

test("a service without genes says so", async () => {
  const handler = () => ({ status: 404, body: replies["/no-such-address"].reply });
  await withClient({ handler }, {}, async (client) => {
    const says = { code: "not_found_route", message: /no gene lists yet/ };
    await assert.rejects(client.gene("TTN"), says);
    await assert.rejects(client.geneVariants("TTN").next(), says);
  });
});

test("a field that is new is kept in every part", async () => {
  const withExtraReleases = (obj) => {
    Object.defineProperty(obj.releases, "__proto__", { value: "2026", enumerable: true, configurable: true, writable: true });
    obj.releases["future.source"] = "new";
    return obj;
  };
  const handler = (call) => {
    const said = structuredClone(conformanceHandler(call));
    addEverywhere(said.body);
    withExtraReleases(said.body);
    return said;
  };
  await withClient({ handler }, {}, async (client) => {
    const totals = withExtraReleases(addEverywhere(structuredClone(replies["/gene/H3-3A?assembly=GRCh38"].reply)));
    const gene = await client.gene("H3-3A");
    assert.deepEqual(gene.tumor.counts[0].more, newFields);
    assert.equal(Object.hasOwn(gene.releases, "__proto__"), true);
    assert.equal(Object.getOwnPropertyDescriptor(gene.releases, "__proto__")?.value, "2026");
    assert.equal(gene.releases["future.source"], "new");
    assert.deepEqual(gene, { ok: true, ...renamed(totals), input: "H3-3A" });
    const found = [];
    for await (const variant of client.geneVariants("H3-3A")) found.push(variant);
    assert.equal(Object.hasOwn(found[0].releases, "__proto__"), true);
    assert.equal(Object.getOwnPropertyDescriptor(found[0].releases, "__proto__")?.value, "2026");
    assert.equal(found[0].releases["future.source"], "new");
    const rows = addEverywhere(structuredClone(expected("H3-3A", "GRCh38")));
    rows.forEach(withExtraReleases);
    // Each row has what stands beside the rows of a page.
    const more = { ...newFields, envelope: newFields };
    assert.deepEqual(found, renamed(rows).map((row) => ({ ...row, more })));
  });
});

test("a signal ends a page that never comes, and a loop may stop early", async () => {
  let arrived;
  const second = new Promise((resolve) => (arrived = resolve));
  let release;
  const held = new Promise((resolve) => (release = resolve));
  const handler = async (call) => {
    if (call.path.includes("/variants/2?")) {
      arrived();
      await held;
    }
    return conformanceHandler(call);
  };
  await withClient({ handler }, {}, async (client) => {
    const stop = new AbortController();
    const reason = new Error("enough");
    let seen = 0;
    await assert.rejects(
      async () => {
        for await (const _ of client.geneVariants("ASMT", { signal: stop.signal })) {
          seen += 1;
          if (seen === 100) second.then(() => stop.abort(reason));
        }
      },
      (error) => error === reason,
    );
    assert.equal(seen, 100);
    for await (const variant of client.geneVariants("ASMT")) {
      assert.equal(variant.hgvsG, expected("ASMT", "GRCh38")[0].hgvs_g);
      break;
    }
    release();
  });
});

test("an explicit null on a gene page field never ends in a TypeError", async () => {
  const handler = (call) => {
    const said = structuredClone(conformanceHandler(call));
    if (call.path.includes("/variants/1?")) {
      said.body.name = null;
      delete said.body.rows[0].name;
    }
    return said;
  };
  await withClient({ handler }, {}, async (client) => {
    const found = [];
    for await (const variant of client.geneVariants("H3-3A")) found.push(variant);
    assert.equal(found.length, expected("H3-3A", "GRCh38").length);
    // The page's field doesn't become the variant's.
    assert.deepEqual([found[0].name, found[0].more], [undefined, { envelope: { name: null } }]);
  });
});

test("an unknown gene reports no partial list in geneVariants", async () => {
  await withClient({ handler: conformanceHandler }, {}, async (client, hgvs) => {
    await assert.rejects(client.geneVariants("NOTAGENE").next(), (error) => {
      assert.ok(error instanceof hgvs.NotFoundError);
      assert.equal(error.code, "gene_not_found");
      assert.equal(error.completed, undefined);
      assert.equal(error.firstUnfinished, undefined);
      return true;
    });
  });
});

test("breaking out of geneVariants closes in-flight page requests", async () => {
  let arrived;
  const secondArrived = new Promise((resolve) => (arrived = resolve));
  let closed;
  const secondClosed = new Promise((resolve) => (closed = resolve));
  let release;
  const held = new Promise((resolve) => (release = resolve));
  const handler = async (call) => {
    if (call.path.includes("/variants/2?")) {
      call.onClose(() => closed());
      arrived();
      await held;
    }
    return conformanceHandler(call);
  };
  // Run in a clean child with a large nursery and no allocations after `break` so GC never closes pages first.
  const script = `
    import { createClient } from "hgvs-sh";
    const client = createClient({ url: process.argv[1] });
    let go;
    const waitBreak = new Promise((r) => (go = r));
    process.stdin.resume();
    process.stdin.on("data", () => go());
    for await (const variant of client.geneVariants("ASMT")) {
      process.stdout.write(variant.hgvsG + "\\n");
      await waitBreak;
      break;
    }
    process.stdout.write("broken\\n");
  `;
  await withServer({ handler }, async ({ url }) => {
    const child = spawn(
      process.execPath,
      ["--max-semi-space-size=64", "--input-type=module", "-e", script, url],
      { stdio: ["pipe", "pipe", "pipe"] },
    );
    let stderr = "";
    child.stderr.on("data", (chunk) => (stderr += chunk.toString("utf8")));
    let lines = "";
    let sawFirst, sawBroken, failFirst, failBroken;
    const firstReady = new Promise((res, rej) => ([sawFirst, failFirst] = [res, rej]));
    const brokenReady = new Promise((res, rej) => ([sawBroken, failBroken] = [res, rej]));
    child.once("exit", (code) => {
      const err = new Error(`child exited early (${code}): ${stderr}`);
      failFirst(err);
      failBroken(err);
    });
    child.stdout.on("data", (chunk) => {
      lines += chunk.toString("utf8");
      const parts = lines.split("\n");
      if (parts.length > 1) sawFirst(parts[0]);
      if (parts.includes("broken")) sawBroken();
    });
    try {
      assert.equal(await firstReady, expected("ASMT", "GRCh38")[0].hgvs_g);
      await secondArrived;
      child.stdin.write("go\n");
      await brokenReady;
      let timer;
      const outcome = await Promise.race([
        secondClosed.then(() => "closed"),
        new Promise((resolve) => {
          timer = setTimeout(() => resolve("timed_out"), 500);
        }),
      ]);
      clearTimeout(timer);
      assert.equal(outcome, "closed", `breaking out of geneVariants must close in-flight page requests (${stderr})`);
    } finally {
      release();
      child.stdin.end();
      child.kill();
      await new Promise((r) => child.once("close", r));
    }
  });
});
