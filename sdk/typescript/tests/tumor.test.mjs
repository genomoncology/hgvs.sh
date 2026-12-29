// What ClinVar's tumor tiers are about, in the same words as the command and the website.
import test from "node:test";
import assert from "node:assert/strict";

import { loadConformance, withServer } from "./server.mjs";

const tiers = loadConformance("annotate/tumor-tiers.json");

test("a summary says what each tier is about", async () => {
  const hgvs = await import("hgvs-sh");
  await withServer({ handler: () => ({ status: 200, body: tiers }) }, async (server) => {
    const client = hgvs.createClient({ url: server.url });
    try {
      const rows = await client.annotate(tiers.results.map(({ input }) => input), { fields: ["clinvar"] });
      const entries = rows.map((row) => row.clinvar.records[0].classifications[0]);
      assert.deepEqual(entries.map(hgvs.classificationSummary), [
        "Tier I - Strong, for diagnosis (7), a better outlook (1); also Tier II - Potential, for diagnosis (3)",
        "Tier I - Strong, for diagnosis (14), a poorer outlook (1), response to a drug (2); also Tier II - Potential, for diagnosis (5)",
        "Tier I - Strong, for a poorer outlook (1)",
        "Tier I - Strong, for response to a drug (3)",
        "Tier I - Strong, for resistance to a drug (1)",
        "Tier I - Strong, for diagnosis (2); also Tier III - Unknown, no use given (1)",
        "Oncogenic",
      ]);
      assert.deepEqual(entries[4].statements, [
        { text: "Tier I - Strong", assertionType: "therapeutic", clinicalSignificance: "resistance", submissions: 1 },
      ]);
    } finally {
      client.close();
    }
  });
  const own = { kind: "somatic_clinical_impact", text: "Tier I - Strong", assertionType: "therapeutic", clinicalSignificance: "toxicity" };
  assert.equal(hgvs.classificationSummary(own), "Tier I - Strong, for therapy, toxicity");
  assert.equal(hgvs.classificationSummary({ kind: "somatic_clinical_impact", text: "Tier I - Strong" }), "Tier I - Strong");
});
