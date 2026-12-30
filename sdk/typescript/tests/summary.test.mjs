// What a variant is at a glance, on the recorded replies of a real service.
import test from "node:test";
import assert from "node:assert/strict";

import { loadConformance, withServer } from "./server.mjs";

const recorded = loadConformance("summary/replies.json");
const braf = "NM_004333.6:c.1799T>A";

const answer = (call) => {
  if (call.path.startsWith("/gene/")) return { status: 200, body: recorded.opened.gene };
  const { variant, fields } = call.jsonBody;
  if (variant === undefined) return { status: 200, body: recorded.list };
  if (fields?.join() === "gnomad") return { status: 200, body: recorded.opened.frequency };
  return { status: 200, body: recorded.answers[variant].reply };
};

const withClient = (handler, use) =>
  withServer({ handler }, async (server) => {
    const hgvs = await import("hgvs-sh");
    const client = hgvs.createClient({ url: server.url });
    try {
      await use(client, server, hgvs);
    } finally {
      client.close();
    }
  });

/** A line as the package names it. */
const typed = (lines) =>
  lines?.map(({ more, other_genes: otherGenes, other_build: otherBuild, ...line }) => ({
    ...line,
    ...(more === undefined ? {} : { rest: more }),
    ...(otherGenes === undefined ? {} : { otherGenes }),
    ...(otherBuild === undefined ? {} : { otherBuild }),
  }));

test("every recorded summary comes through", async () => {
  await withClient(answer, async (client, server) => {
    for (const [name, { reply }] of Object.entries(recorded.answers)) {
      const found = await client.annotate(name);
      assert.deepEqual(found.summary, typed(reply.summary), name);
      assert.deepEqual(found.nothingFound, typed(reply.nothing_found), name);
      assert.deepEqual(found.notHeld, reply.not_held, name);
    }
    const sent = recorded.list.results;
    const rows = await client.annotate(sent.map(({ input }) => input), { fields: ["summary"] });
    assert.deepEqual(server.calls.at(-1).jsonBody.fields, ["summary"]);
    rows.forEach((row, at) => assert.deepEqual(row.summary, typed(sent[at].summary)));
  });
});

test("one call opens a line", async () => {
  await withClient(answer, async (client, server, hgvs) => {
    const found = await client.annotate(braf);
    assert.equal("fields" in server.calls.at(-1).jsonBody, false);
    const [first] = found.summary;
    assert.deepEqual(first, {
      about: "frequency",
      finding: "2 of 730,309 people in gnomAD have it",
      rest: "Seen in 1 South Asian and 1 European (non-Finnish) person. Nobody has two copies.",
      source: "gnomAD 4.1 exomes, April 19, 2024",
      status: "seen",
      open: { fields: ["gnomad"] },
    });
    const counts = await client.openLine(found, first);
    assert.equal(counts.gnomad.status, first.status);
    assert.deepEqual(server.calls.at(-1).jsonBody, {
      variant: braf, assembly: "GRCh38", transcripts: "canonical", fields: ["gnomad"],
    });
    const gene = await client.openLine(found, found.summary.find(({ about }) => about === "gene"));
    assert.equal(gene.gene, "BRAF");
    assert.equal(server.calls.at(-1).path, "/gene/BRAF?assembly=GRCh38");
    await assert.rejects(client.openLine(found, { about: "frequency", finding: "nobody knows" }), (error) => {
      assert.ok(error instanceof hgvs.InvalidInputError);
      return /nothing more/.test(error.message);
    });
  });
});

test("an older service has no summary, and a newer one can have new words", async () => {
  const { summary, nothing_found, not_held, ...older } = recorded.answers[braf].reply;
  await withClient(() => ({ status: 200, body: older }), async (client) => {
    const found = await client.annotate(braf);
    for (const part of ["summary", "nothingFound", "notHeld"]) assert.equal(part in found, false);
    assert.equal(found.clinvar.records[0].variantId, 13961);
  });
  const line = { ...summary[0], about: "moonlight", status: "half_seen", color: "blue" };
  const newer = { ...older, summary: [line], nothing_found, not_held: [{ about: "starlight", finding: "Starlight" }] };
  await withClient(() => ({ status: 200, body: newer }), async (client) => {
    const found = await client.annotate(braf);
    const [{ about, status, more }] = found.summary;
    assert.deepEqual({ about, status, more }, { about: "moonlight", status: "half_seen", more: { color: "blue" } });
    assert.equal(found.notHeld[0].about, "starlight");
  });
});

test("a new source keeps its own field names", async () => {
  for (const info of [{}, { fields: { hgvs_g: "Place" } }, { fields: { newsource: "Evidence" } }]) {
    const reply = (call) => ({ status: 200, body: call.path === "/info" ? info : {
      input: braf, status: "ok", assembly: "GRCh38", hgvs_g: "NC_000007.14:g.140753336A>T",
      releases: { newsource: "May" }, newsource: { first_seen: 7 },
    } });
    await withClient(reply, async (client, server) => {
      const ask = () => client.annotate(braf, { fields: ["newsource"] });
      if (info.fields?.newsource) {
        assert.deepEqual((await ask()).more.newsource, { first_seen: 7 });
        assert.deepEqual(server.calls.at(-1).jsonBody.fields, ["newsource"]);
      } else {
        await assert.rejects(ask(), /newsource/);
        assert.deepEqual(server.calls.map(call => call.path), ["/info"]);
      }
    });
  }
});

test("a released source can be silent beside a precise score", async () => {
  const reply = (call) => ({ status: 200, body: call.path === "/info" ? {
    fields: { constraint: "Scores", gnomad_mt: "Counts" },
  } : {
    input: braf, status: "ok", assembly: "GRCh38", hgvs_g: "NC_000007.14:g.140753336A>T",
    releases: { constraint: "May", gnomad_mt: "3.1" }, constraint: { score: 6.6432e-21 },
  } });
  await withClient(reply, async (client) => {
    const result = await client.annotate(braf, { fields: ["constraint", "gnomad_mt"] });
    assert.equal(result.more.constraint.score, 6.6432e-21);
    assert.equal(result.more.gnomad_mt, "The service sent nothing from this source.");
  });
});
