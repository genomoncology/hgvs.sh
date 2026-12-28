// Changes that ClinVar has only in another record, on the recorded replies of a real service.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { loadConformance, withServer } from "./server.mjs";

const recorded = loadConformance("elsewhere/replies.json");

const handler = (call) => {
  const { variants, assembly } = JSON.parse(call.body);
  const reply = call.path === "/annotate" ? recorded.annotate : recorded.search[assembly ?? "GRCh38"];
  const results = variants.map((name) => reply.results.find(({ input }) => input === name));
  return { status: 200, body: { ...reply, results } };
};

test("a change without a record of its own says where ClinVar has it", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({ handler }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const rows = await client.annotate(recorded.annotate.results.map(({ input }) => input));
      const found = Object.fromEntries(rows.map(({ input, clinvar }) => [input, clinvar]));
      const together = found["NM_020919.4:c.3529G>T"];
      assert.deepEqual(together, {
        status: "no_match",
        onlyTogether: {
          variantId: 208553,
          combinations: [{
            variantId: 42138,
            with: [{
              variantId: 242672,
              name: "NM_020919.4(ALS2):c.1821_1825dup (p.Glu609fs)",
              variant: "NM_020919.4:c.1821_1825dup",
            }],
          }],
        },
      });
      assert.equal(hgvs.clinvarElsewhere(together), "Only together with others");
      const haplotype = found["NM_000769.4:c.680C>T"];
      assert.deepEqual(haplotype, {
        status: "no_match",
        asHaplotype: { variantId: 39353, name: "CYP2C19*10", classifiedFor: "drug_response" },
      });
      assert.equal(hgvs.clinvarElsewhere(haplotype), "As the haplotype CYP2C19*10");
      assert.deepEqual(found["NM_020919.4:c.3529G>C"], { status: "no_match" });
      assert.equal(hgvs.clinvarElsewhere(found["NM_020919.4:c.3529G>C"]), undefined);
      assert.equal(hgvs.clinvarElsewhere(found["chr7|140753336|A|T"]), undefined);
      // ClinVar files it as a haplotype that holds this one change, so it has a record.
      assert.deepEqual(found["NM_000448.3:c.987del"].records.map(({ variantId }) => variantId), [624577]);
      const names = ["chr7:g.140753336A>T p.V640E", "chr7:g.140753336A>T p.V600E"];
      const read = (await client.search(names)).map(({ readAs }) => [readAs.proteinAgrees, readAs.proteinAgreesOn]);
      assert.deepEqual(read, [[true, "NM_001374244.1"], [true, undefined]]);
    } finally {
      client.close();
    }
  });
});

test("what ClinVar has elsewhere comes through beside a record", async () => {
  const hgvs = await import("hgvs-sh");
  const name = "chr7|140753336|A|T";
  const row = (input) => recorded.annotate.results.find((one) => one.input === input);
  // The recorded replies have these fields only beside `no_match`, so they are put together by hand.
  const beside = structuredClone(row(name));
  beside.clinvar.only_together = row("NM_020919.4:c.3529G>T").clinvar.only_together;
  beside.clinvar.as_haplotype = row("NM_000769.4:c.680C>T").clinvar.as_haplotype;
  const replies = [{ status: 200, body: { ...recorded.annotate, results: [beside] } }];
  await withServer({ replies }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const [{ clinvar }] = await client.annotate([name]);
      assert.equal(clinvar.records.length, beside.clinvar.records.length);
      assert.equal(clinvar.onlyTogether.variantId, 208553);
      assert.deepEqual(clinvar.asHaplotype, { variantId: 39353, name: "CYP2C19*10", classifiedFor: "drug_response" });
      assert.equal(clinvar.more, undefined);
      assert.equal(hgvs.clinvarElsewhere(clinvar), undefined);
    } finally {
      client.close();
    }
  });
});

test("the Node guide's clinvarElsewhere snippet runs with the guide's hgvs import", async () => {
  const hgvs = await import("hgvs-sh");
  const root = process.env.HGVS_REPO_ROOT;
  assert.ok(root, "HGVS_REPO_ROOT must point to the repository root");
  const guide = fs.readFileSync(path.join(root, "docs/guides/node.md"), "utf8");
  const prose = guide.replace(/```[\s\S]*?```/g, "");
  const snippet = prose.match(/`([^`\n]*clinvarElsewhere\([^`\n]*\))`/)?.[1];
  assert.ok(snippet, "docs/guides/node.md must show a clinvarElsewhere call");
  const answer = {
    clinvar: {
      status: "no_match",
      onlyTogether: {
        variantId: 208553,
        combinations: [{ variantId: 42138, with: [] }],
      },
    },
  };
  const run = new Function("hgvs", "answer", `return (${snippet});`);
  assert.equal(run(hgvs, answer), "Only together with others");
});
