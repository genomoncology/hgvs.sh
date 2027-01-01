// Searches against the recorded replies of a real service, the same for every client.
import test from "node:test";
import assert from "node:assert/strict";

import { addEverywhere, conformanceHandler, loadConformance, newFields, withServer, withoutNew } from "./server.mjs";

const recorded = loadConformance("search/replies.json");
const builds = ["GRCh38", "GRCh37"];

const camel = (name) => name.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());

/**
 * The service's answer with this package's names. Names inside `releases` and `details` stay, and a field
 * that is new stays in `more` as it came.
 */
function renamed(value, inside = "") {
  if (Array.isArray(value)) return value.map((item) => renamed(item, inside));
  if (value === null || typeof value !== "object" || ["releases", "details"].includes(inside)) {
    return value;
  }
  const [known, more] = withoutNew(value);
  const fields = Object.entries(known).map(([key, item]) => [camel(key), renamed(item, key)]);
  return { ...Object.fromEntries(fields), ...more };
}

function kindOf(reply) {
  if (reply.readings) return "readings";
  if (reply.changes) return "changes";
  return reply.hgvs_g ? "variant" : "unknown";
}

const expected = (reply) => ({ ok: true, kind: kindOf(reply), ...renamed(reply) });

async function withClient(server, options, use) {
  const hgvs = await import("hgvs-sh");
  await withServer(server, async ({ url }) => {
    const client = hgvs.createClient({ url, ...options });
    try {
      await use(client, hgvs);
    } finally {
      client.close();
    }
  });
}

test("only the service names a change, even among readings", async () => {
  await withClient({ handler: conformanceHandler }, {}, async (client) => {
    assert.deepEqual((await client.search("BRAF V600E")).answer, {
      address: "/variant/GRCh38-7-140753336-A-T",
      because: "the only change of a single base, and ClinVar has a record of it",
    });
    assert.equal((await client.search("PTEN K183*")).answer, undefined);
    const multiple = await client.search("MECP2 Arg306Cys");
    assert.equal(multiple.readings.length, 2);
    assert.equal(multiple.answer, undefined);
    const older = await client.search("HBB E6V");
    assert.equal(older.answer.address, older.readings[0].changes[0].address);
  });
});

test("every recorded answer and refusal comes through a search", async () => {
  for (const assembly of builds) {
    await withClient({ handler: conformanceHandler }, { assembly }, async (client) => {
      for (const [name, { http_status, reply }] of Object.entries(recorded[assembly].single)) {
        if (name.trim() === "") continue;
        if (http_status === 200) {
          assert.deepEqual(await client.search(name), { ...expected(reply), input: name }, name);
        } else {
          await assert.rejects(client.search(name), (error) => {
            assert.equal(error.code, reply.error.code, name);
            assert.deepEqual(error.details ?? {}, reply.error.details, name);
            assert.ok(!error.message.includes("`/"), name);
            if (name === "BRAF") assert.ok(error.message.endsWith('ask `geneVariants("BRAF")`.'));
            return true;
          });
        }
      }
    });
  }
});

test("a paper's list keeps its order with each refusal in its place", async () => {
  for (const assembly of builds) {
    await withClient({ handler: conformanceHandler }, {}, async (client) => {
      const { results, ...shared } = recorded[assembly].paper.reply;
      const names = results.map((row, i) => ` ${row.input}${" ".repeat(i)}`);
      const rows = await client.search(new Set(names), { assembly });
      assert.equal(rows.length, 10);
      for (const [i, row] of rows.entries()) {
        if (row.ok) {
          assert.deepEqual(row, { ...expected({ ...shared, ...results[i] }), input: names[i] });
        } else {
          assert.equal(row.input, names[i]);
          assert.equal(row.error.code, results[i].error.code);
        }
      }
      assert.deepEqual(rows.flatMap((row, i) => (row.ok ? [] : [i])), [3, 7]);
    });
  }
});

test("a field that nobody knows is kept in every part", async () => {
  const handler = (call) => {
    const said = structuredClone(conformanceHandler(call));
    addEverywhere(said.body);
    return said;
  };
  await withClient({ handler }, {}, async (client) => {
    for (const name of ["BRAF V600E", "KRAS G12X", "HBB E6V", "SOD1 V119L", "BRCA2 6174delT"]) {
      const reply = addEverywhere(structuredClone(recorded.GRCh38.single[name].reply));
      assert.deepEqual(await client.search(name), { ...expected(reply), input: name }, name);
    }
    const { more, readAs } = await client.search("BRCA2 6174delT");
    assert.deepEqual([more, readAs.more], [newFields, newFields]);
  });
});

test("the service's sentences about the reading come through", async () => {
  // A recorded reply. The sentences were added by hand, because no service sends them yet.
  const body = loadConformance("additions/read-as.json");
  await withClient({ handler: () => ({ status: 200, body }) }, {}, async (client) => {
    const { readAs } = await client.search("BRCA2 6174delT");
    assert.deepEqual(readAs.said, body.read_as.said);
    assert.equal(readAs.more, undefined);
  });
});

test("where else a name fits comes through", async () => {
  const body = loadConformance("additions/other-places.json");
  await withClient({ handler: () => ({ status: 200, body }) }, {}, async (client) => {
    const found = await client.search(body.results.map((row) => row.input));
    const { hgvs_g: hgvsG, ...first } = body.results[0].read_as.other_places.first;
    // The last one states its transcript, so nobody compared.
    assert.deepEqual(found.map((row) => row.readAs.otherPlaces), [{ count: 2, first: { ...first, hgvsG } }, { count: 0 }, undefined]);
    assert.ok(found.every((row) => row.readAs.more === undefined));
  });
});

test("every release name reaches the caller, including __proto__", async () => {
  const withProto = (obj) => {
    const out = structuredClone(obj);
    Object.defineProperty(out.releases, "__proto__", { value: "2026", enumerable: true, configurable: true, writable: true });
    out.releases["a.b"] = "next";
    return out;
  };
  const searchBody = withProto(loadConformance("additions/read-as.json"));
  const annotateBody = withProto(loadConformance("annotate/one-gene.json"));
  const infoBody = loadConformance("info/one-build.json");
  infoBody.assemblies[0].sources.push("__proto__", "a.b");
  Object.defineProperty(infoBody.assemblies[0].releases, "__proto__", { value: "2026", enumerable: true, configurable: true, writable: true });
  infoBody.assemblies[0].releases["a.b"] = "next";
  const handler = ({ path }) => {
    if (path === "/info") return { status: 200, body: infoBody };
    if (path === "/annotate") return { status: 200, body: annotateBody };
    return { status: 200, body: searchBody };
  };
  await withClient({ handler }, {}, async (client) => {
    for (const rels of [
      (await client.search("BRCA2 6174delT")).releases,
      (await client.annotate("chr7|140753336|A|T")).releases,
      (await client.info()).assemblies[0].releases,
    ]) {
      assert.equal(Object.hasOwn(rels, "__proto__"), true);
      assert.equal(Object.getOwnPropertyDescriptor(rels, "__proto__")?.value, "2026");
      assert.equal(rels["a.b"], "next");
    }
  });
});

test("a search keeps an answer of an unknown kind", async () => {
  const { changes: _, answer: omitted, ...body } = recorded.GRCh38.single["BRAF V600E"].reply;
  body.new_things = [{ first_name: 1 }];
  await withClient({ handler: () => ({ status: 200, body }) }, {}, async (client) => {
    const answer = await client.search("BRAF V600E");
    assert.equal(answer.kind, "unknown");
    assert.deepEqual(answer.more, { new_things: [{ first_name: 1 }], gene: "BRAF", fits_canonical: true });
    assert.equal(answer.gene, undefined);
  });
  const shared = { status: "ok", assembly: "GRCh38", releases: { names: "1" }, input: "x" };
  for (const more of [
    { hgvs_g: "NC_000007.14:g.140753336A>T" },
    { hgvs_g: "NC_000007.14:g.140753336A>T", names: "BRAF V600E" },
    { gene: ["BRAF", "KIAA1549"] },
    { clinvar: [{ variant_id: 13961 }] },
  ]) {
    await withClient({ handler: () => ({ status: 200, body: { ...shared, ...more } }) }, {}, async (client) => {
      const answer = await client.search("x");
      assert.deepEqual([answer.kind, answer.more], ["unknown", more]);
    });
  }
});

test("messages name functions, and an empty name is called empty", async () => {
  const error = {
    code: "unsupported_syntax",
    message: "Several DNA changes can give one protein change. Send this to `/search` to list them.",
    details: { send_to: "/search" },
  };
  const handler = ({ path, jsonBody }) => {
    if (path === "/search") {
      return { status: 404, body: { error: { code: "not_found_route", message: "Nothing is here." } } };
    }
    if (jsonBody.variants) {
      const results = jsonBody.variants.map((input) => ({ status: "error", input, error }));
      return { status: 200, body: { assembly: "GRCh38", releases: {}, results } };
    }
    return { status: 422, body: { error } };
  };
  await withClient({ handler }, {}, async (client) => {
    await assert.rejects(client.annotate("BRAF V600E"), /Send this to `search` to list them/);
    const [refused, empty] = await client.annotate(["BRAF V600E", "  "]);
    assert.match(refused.error.message, /`search`/);
    assert.deepEqual([empty.error.code, empty.error.message], ["invalid_input", "The name is empty."]);
    await assert.rejects(client.annotate(" "), { code: "invalid_input", message: /The name is empty/ });
    await assert.rejects(client.search("BRAF V600E"), /This service has no search yet.*`annotate`/);
  });
});

test("a change shared by X and Y keeps both addresses once", async () => {
  await withClient({ handler: conformanceHandler }, {}, async (client) => {
    const { changes: [change] } = await client.search("SHOX R168W");
    assert.equal(change.address, "/variant/GRCh38-X-640836-C-T?transcripts=NM_000451.3");
    assert.equal(change.addressOnY, "/variant/GRCh38-Y-640836-C-T?transcripts=NM_000451.3");
    assert.equal(change.more, undefined);
  });
});

for (const [method, fixture] of [
  ["cToP", "map/protein-gene.json"],
  ["validate", "validate/wrong-gene.json"],
  ["search", "search/number.json"],
]) {
  test(`recorded answer for ${fixture}`, async () => {
    const body = loadConformance(fixture);
    await withClient({ replies: [{ status: 200, body }] }, {}, async (client) => {
      const answer = await client[method](body.input);
      const kind = method === "search" ? { kind: "number" } : {};
      assert.deepEqual(answer, { ok: true, ...kind, ...renamed(body) });
    });
  });
}

for (const fixture of ["number-dbsnp", "number-merged", "number-dbsnp-record"]) {
  test(`a number that only dbSNP lists: ${fixture}`, async () => {
    const body = loadConformance(`search/${fixture}.json`);
    await withClient({ replies: [{ status: 200, body }] }, {}, async (client) => {
      const answer = await client.search(body.input);
      assert.equal(answer.kind, "number");
      assert.equal(answer.number, body.number);
      assert.deepEqual(answer.more, { label: body.label });
      assert.deepEqual(answer.variants.map((one) => one.hgvsG), body.variants.map((one) => one.hgvs_g));
      for (const one of answer.variants) {
        assert.equal("variantId" in one, false);
        assert.equal(one.more.rsid, body.number);
      }
      assert.deepEqual(answer.variants.map((one) => one.clinvar.records?.[0].variantId),
        body.variants.map((one) => one.clinvar.records?.[0].variant_id));
    });
  });
}
