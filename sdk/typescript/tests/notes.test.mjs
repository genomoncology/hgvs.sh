// What the service adds to an answer in a sentence, on the recorded replies of a real service.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { loadConformance, withServer } from "./server.mjs";

const recorded = loadConformance("notes/replies.json");
const there = {
  assembly: "GRCh37",
  hgvsG: "NC_000017.10:g.7577538C>T",
  gene: "TP53",
  hgvsC: "NM_000546.6:c.743G>A",
  message: "Read on GRCh38. On GRCh37 the same number is TP53 c.743G>A.",
};
const otherBases =
  "On GRCh37 the genome has other bases here than NM_004260.4, so a paper can have another name for this change.";

// gnomAD's frequencies were recorded too, and nobody asks for them here.
const withoutGnomad = ({ gnomad, ...rest }) => rest;

const handler = (call) => {
  const { variant, variants, assembly } = JSON.parse(call.body);
  const { results, ...rest } = recorded[call.path.slice(1)][assembly ?? "GRCh38"];
  const reply = { ...rest, releases: withoutGnomad(rest.releases) };
  const row = (name) => withoutGnomad(results.find(({ input }) => input === name));
  const body = variants ? { ...reply, results: variants.map(row) } : { ...reply, ...row(variant) };
  return { status: 200, body };
};

const withClient = (settings, use, respond = handler) =>
  withServer({ handler: respond }, async (server) => {
    const { createClient } = await import("hgvs-sh");
    const client = createClient({ url: server.url, ...settings });
    try {
      await use(client);
    } finally {
      client.close();
    }
  });

for (const [lookUp, name] of [["annotate", "17|7577538|C|T"], ["search", "17:7577538 C>T"]]) {
  test(`${lookUp} names the place of a position without its build on the other one`, async () => {
    await withClient({}, async (client) => {
      assert.deepEqual((await client[lookUp](name)).sameNumberOnOtherBuild, there);
      const rows = await client[lookUp]([name, name]);
      assert.deepEqual(rows.map((row) => row.sameNumberOnOtherBuild), [there, there]);
      // Whoever names the build doesn't see it.
      const options = { assembly: "GRCh38" };
      assert.ok(!("sameNumberOnOtherBuild" in (await client[lookUp](name, options))));
      assert.ok(!("sameNumberOnOtherBuild" in (await client[lookUp]([name], options))[0]));
    });
    await withClient({ assembly: "GRCh38" }, async (client) => {
      assert.equal((await client[lookUp](name)).sameNumberOnOtherBuild, undefined);
    });
    // A build from the environment, config file or profile says nothing about this position.
    const prev = process.env.HGVS_ASSEMBLY;
    process.env.HGVS_ASSEMBLY = "GRCh38";
    try {
      await withClient({}, async (client) => {
        assert.deepEqual((await client[lookUp](name)).sameNumberOnOtherBuild, there);
        assert.deepEqual((await client[lookUp]([name]))[0].sameNumberOnOtherBuild, there);
      });
    } finally {
      if (prev === undefined) delete process.env.HGVS_ASSEMBLY;
      else process.env.HGVS_ASSEMBLY = prev;
    }
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "hgvs-notes-"));
    const fileCfg = path.join(dir, "file.toml");
    const profCfg = path.join(dir, "prof.toml");
    fs.writeFileSync(fileCfg, 'assembly = "GRCh38"\n');
    // Base file uses GRCh37 so the profile's GRCh38 cannot be masked by the base file.
    fs.writeFileSync(profCfg, 'assembly = "GRCh37"\n[profiles.lab]\nassembly = "GRCh38"\n');
    try {
      for (const opts of [{ config: fileCfg }, { config: profCfg, profile: "lab" }]) {
        await withClient(opts, async (client) => {
          assert.deepEqual((await client[lookUp](name)).sameNumberOnOtherBuild, there);
          assert.deepEqual((await client[lookUp]([name]))[0].sameNumberOnOtherBuild, there);
        });
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
}

test("a name where the genome has other bases has a note", async () => {
  await withClient({}, async (client) => {
    const names = [["annotate", "chr8|145738769|GC|G"], ["search", "chr8:g.145738770del p.Leu765fs"]];
    for (const [lookUp, name] of names) {
      const found = await client[lookUp](name, { assembly: "GRCh37" });
      assert.deepEqual(found.names[0].note, { code: "other_bases", message: otherBases });
    }
  });
});

test("annotation keeps the service's sentences and the protein it couldn't compare", async () => {
  const body = loadConformance("annotate/no-clinvar-match.json");
  body.read_as = {
    name: body.input, assembly: "GRCh38", assembly_from: "request", chose_default_transcript: false,
    said: ["p.? wasn't compared."], not_compared: ["p.?"],
  };
  body.input += " (p.?)";
  await withClient({}, async (client) => {
    const { readAs } = await client.annotate(body.input);
    assert.deepEqual(readAs.said, ["p.? wasn't compared."]);
    assert.deepEqual(readAs.notCompared, ["p.?"]);
  }, () => ({ status: 200, body }));
});

test("warnings stay with their transcript and ClinVar record", async () => {
  const { results, ...shared } = loadConformance("warnings.json").search.GRCh37;
  await withClient({ assembly: "GRCh37" }, async (client) => {
    const pik = await client.search("PIK3CA p.H1047R");
    assert.deepEqual(pik.changes[0].clinvar.records[0].somaticOnly, {
      count: 28, total: 44, message: "28 of 44 submissions: somatic, not inherited",
    });
    const gba = await client.search("GBA1 p.N409S");
    assert.equal(gba.geneToday, "GBA1");
    assert.equal(gba.changes[0].fromSpliceSite, 2);
    const taz = await client.search("NM_000116.5:c.590G>T");
    assert.equal(taz.names[0].geneToday, "TAFAZZIN");
  }, ({ body }) => ({ status: 200, body: { ...shared, ...results.find(r => r.input === JSON.parse(body).variant) } }));
});
