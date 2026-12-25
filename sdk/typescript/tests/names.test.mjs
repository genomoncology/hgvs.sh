// People join an answer to their own table by the name they sent, so it comes back as typed.
import test from "node:test";
import assert from "node:assert/strict";

import { conformanceHandler, withServer } from "./server.mjs";

const name = "NM_004333.6:c.1799T>A";
const cells = [` ${name}`, name, name, `${name}\t`, "  "];

test("a name comes back as it was typed", async () => {
  const hgvs = await import("hgvs-sh");
  const functions = ["parse", "validate", "normalize", "transcripts", "gToC", "cToG", "cToP", "annotate"];
  const sent = [];
  const handler = (call) => {
    sent.push(call.jsonBody.variants ?? call.jsonBody.variant);
    return conformanceHandler(call);
  };
  await withServer({ handler }, async ({ url }) => {
    const client = hgvs.createClient({ url });
    try {
      for (const ask of functions) {
        const rows = await client[ask](cells);
        assert.deepEqual(rows.map((row) => row.input), cells, ask);
        assert.equal((await client[ask](cells[0])).input, cells[0], ask);
        assert.deepEqual(sent.splice(0), [[name, name, name, name, ""], name], ask);
      }
      const [refused] = await client.parse([" not-hgvs ", name]);
      assert.deepEqual([refused.ok, refused.input], [false, " not-hgvs "]);
      const streamed = [];
      for await (const row of client.annotateStream(cells)) streamed.push(row.input);
      assert.deepEqual(streamed, cells);
    } finally {
      client.close();
    }
  });
});
