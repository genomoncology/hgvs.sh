// Names that ClinVar lists in another record, on the recorded replies of a real service.
import test from "node:test";
import assert from "node:assert/strict";

import { loadConformance, withServer } from "./server.mjs";

const recorded = loadConformance("listed/replies.json");
const col18a1 = "NM_001379500.1:c.2832A>C";
const noRecord = "NM_005045.4:c.6523+43_6523+44insTACATTG";

const handler = (call) => {
  const { variants, assembly, fields } = JSON.parse(call.body);
  // HTT's transcript has no protein, so the service answers only a request for ClinVar alone.
  const reply = recorded[fields?.join() === "clinvar" ? "clinvar" : call.path.slice(1)][assembly ?? "GRCh38"];
  const results = variants.map((name) => reply.results.find(({ input }) => input === name));
  return { status: 200, body: { ...reply, results } };
};

const withClient = (service, settings, use) =>
  withServer({ handler: service }, async (server) => {
    const hgvs = await import("hgvs-sh");
    const client = hgvs.createClient({ url: server.url, ...settings });
    try {
      await use(client, hgvs);
    } finally {
      client.close();
    }
  });

const typed = (entries) => entries?.map(({ variant_id: variantId, ...entry }) => ({ variantId, ...entry }));

test("every recorded entry comes through, beside records or in place of them", async () => {
  for (const assembly of ["GRCh38", "GRCh37"]) {
    await withClient(handler, { assembly }, async (client, hgvs) => {
      for (const part of ["annotate", "clinvar", "search"]) {
        const sent = recorded[part][assembly].results;
        const names = sent.map(({ input }) => input);
        const rows = part === "clinvar" ? await client.annotate(names, { fields: [part] }) : await client[part](names);
        let listed = 0;
        rows.forEach(({ clinvar }, at) => {
          if (sent[at].status === "error") return;
          const was = sent[at].clinvar;
          assert.deepEqual(clinvar.listedByName, typed(was.listed_by_name), sent[at].input);
          assert.equal("listedByName" in clinvar, "listed_by_name" in was);
          assert.equal(clinvar.records?.[0].variantId, was.records?.[0].variant_id);
          if (was.records) assert.equal(hgvs.clinvarElsewhere(clinvar), undefined);
          listed += clinvar.listedByName?.length ?? 0;
        });
        assert.ok(listed > 3);
      }
    });
  }
  await withClient(handler, {}, async (client, hgvs) => {
    const [beside, alone] = (await client.annotate([col18a1, noRecord])).map(({ clinvar }) => clinvar);
    assert.equal(beside.records[0].variantId, 3340102);
    assert.deepEqual(beside.listedByName, [{ variantId: 340260, name: col18a1, change: "NC_000021.9:g.45504529A>C" }]);
    assert.equal(alone.status, "no_match");
    assert.equal(hgvs.clinvarElsewhere(alone), "Name listed for another change");
  });
});

test("a reason that is new to the package is handed on", async () => {
  const { results, ...rest } = recorded.annotate.GRCh38;
  const row = results.find(({ input }) => input === noRecord);
  const listed = [{ variant_id: 7, name: noRecord, place: "on_the_moon" }];
  const body = { ...rest, results: [{ ...row, clinvar: { status: "no_match", listed_by_name: listed } }] };
  await withClient(() => ({ status: 200, body }), {}, async (client, hgvs) => {
    const [{ clinvar }] = await client.annotate([noRecord]);
    assert.deepEqual(clinvar.listedByName, typed(listed));
    assert.equal(hgvs.clinvarElsewhere(clinvar), "Name listed");
  });
});

test("atPlace belongs to the miss", async () => {
  const body = loadConformance("at-place.json").clinvar.GRCh37;
  await withClient(() => ({ status: 200, body }), { assembly: "GRCh37" }, async (client) => {
    const [miss, hit] = await client.annotate(body.results.map(row => row.input), { fields: ["clinvar"] });
    assert.deepEqual(miss.clinvar.atPlace, {
      message: "ClinVar has a record at this place for NM_000130.5:c.1600C>T, a different change.",
      address: "/variant/GRCh37-1-169519050-G-A",
      hgvsC: "NM_000130.5:c.1600C>T",
    });
    assert.equal("atPlace" in hit.clinvar, false);
  });
});
