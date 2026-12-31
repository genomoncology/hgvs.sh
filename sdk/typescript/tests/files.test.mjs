import assert from "node:assert/strict";
import { test } from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { gzipSync, gunzipSync } from "node:zlib";
import { spawnSync } from "node:child_process";
import * as hgvs from "hgvs-sh";
import { repoRoot, withServer } from "./server.mjs";

const root = path.join(repoRoot(), "conformance/files");
const file = (...names) => path.join(root, ...names);
const read = name => fs.readFileSync(file(name), "utf8");
const json = name => JSON.parse(read(name));
const cases = json("questions.json");
const service = json("service.json");
const offline = { lookup: false };

if (process.env.HGVS_TEST_SHARE) {
  test("read and save a VCF on a share", async () => {
    const source = path.join(process.env.HGVS_TEST_SHARE, "variants.vcf");
    const out = path.join(process.env.HGVS_TEST_SHARE, "saved.vcf");
    fs.copyFileSync(file("states.vcf"), source);
    await hgvs.streamVcf(source, offline).save(out);
    const copy = await hgvs.openVcf(out, offline);
    try {
      assert.equal(await copy.count(), 3);
    } finally {
      await copy.close();
    }
  });
}

function scratch(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "files-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function replies(name = "states.json", transcripts) {
  const data = json(name);
  const s = service.vcf;
  return ({ method, path, jsonBody: body }) => {
    if (method === "GET" && path === "/info") return { body: json(s.info) };
    assert.deepEqual([method, path, body.assembly, body.transcripts],
      [s.method, s.path, s.assembly, transcripts ?? s.transcripts]);
    const releases = { ...s.releases };
    for (const [key, value] of Object.entries(s.whenRequested)) {
      if (body.fields.some(f => f.startsWith(key))) releases[key] = value;
    }
    const results = body.variants.map(input => {
      const key = input.endsWith(s.optionalSuffix) ? input.slice(0, -s.optionalSuffix.length) : input;
      assert.ok(data[key], key);
      const row = { ...data[key], input };
      for (const field in s.whenRequested) if (!(field in releases)) delete row[field];
      return row;
    });
    return { body: { assembly: s.assembly, releases, results } };
  };
}

function serve(handler, run) {
  return withServer({ handler }, async server => {
    hgvs.configure({ url: server.url, maxRetries: 0 });
    try { await run(server); } finally { hgvs.configure(); }
  });
}

test("a failed lookup leaves the other counts", () => {
  const reply = replies();
  return serve(call => {
    const answer = reply(call);
    if (answer.body.results) {
      answer.body.results = answer.body.results.map(row => row.input.includes("|100000002|") ? null : row);
    }
    return answer;
  }, async () => {
    const v = await hgvs.openVcf(file("states.vcf"));
    try {
      assert.equal(await v.count({ filter: "gene = TP53" }), 1);
      assert.equal((await v.progress()).failed, 1);
      const menu = await v.choices("gene");
      assert.equal(menu.failed, 1);
      assert.deepEqual(choices(menu), {TP53: 1});
      assert.equal((await v.choices("position")).failed, undefined);
      const chart = await v.effectBars();
      assert.equal(chart.failed, 1);
      assert.equal(chart.bars.find(bar => bar.id === "missense").count, 1);
    } finally { await v.close(); }
  });
});

test("count a compressed VCF without contacting the service", t => serve(replies(), async server => {
  const q = cases.counts;
  const name = path.join(scratch(t), "case.vcf.gz");
  fs.writeFileSync(name, gzipSync(read(q.file)));
  const v = await hgvs.openVcf(name);
  for (const {filter, count} of q.questions) assert.equal(await v.count({ filter }), count);
  await v.close();
  await assert.rejects(v.count(), /closed/);
  assert.deepEqual(server.calls, []);
}));

for (const q of [cases.frame, cases.frequency, cases.refusals]) {
  test(q.how, () => serve(replies(q.replies, q.transcripts), async () => {
    const v = await hgvs.openVcf(file(q.file), { transcripts: q.transcripts });
    if (q.positions) assert.deepEqual((await v.rows({ filter: q.filter })).map(r => r.position), q.positions);
    for (const extra of q.causes ? [[], q.causes] : [[]]) {
      const columns = [...Object.keys(q.values), ...extra];
      const rows = await v.rows({ columns, filter: q.causes ? q.filter : undefined });
      for (const key in q.values) {
        assert.deepEqual(rows.map(r => r[key]), q.values[key], key);
        assert.ok(hgvs.VCF_COLUMNS[key].description);
      }
      for (const key in q.states) assert.deepEqual(rows.map(r => r[key + "_state"]), q.states[key], key);
    }
    await v.close();
  }));
}

const diagrams = { family: "familyCounts", tumor_normal: "tumorNormalCounts", shares: "shareBars", effects: "effectBars" };
for (const folder of fs.readdirSync(root).filter(f => fs.existsSync(file(f, "cases.json")))) {
  const suite = json(folder + "/cases.json");
  test(folder + " circle and bar answers", () => serve(replies(folder + "/" + (suite.replies ?? "../states.json")), async () => {
    for (const q of suite.cases) {
      const { roles, sample, assembly, transcripts, ped } = { ...suite, ...q };
      const v = await hgvs.openVcf(file(folder, suite.file), { roles, sample, assembly, transcripts, ped: ped && file(folder, ped) });
      const answer = v[diagrams[q.kind]]({ within: q.within, who: q.who });
      if (q.expectedError) await assert.rejects(answer, { code: q.expectedError.code });
      else assert.deepEqual(await answer, q.expected, q.name);
      await v.close();
    }
  }));
}

function suite(q, lookup = false) {
  return hgvs.openVcf(file(q.folder, q.file ?? "variants.vcf"), {
    lookup, sample: q.sample, ped: q.ped ? file(q.folder, "family.ped") : undefined,
  });
}

test("all menu counts match their filters and the independent answers", () => serve(replies(), async () => {
  const checked = new Set();
  for (const q of cases.menuAnswers) {
    const v = await suite({ folder: "", ...q }, !!q.replies);
    for (const [key, expected] of Object.entries(q.expected)) {
      checked.add(key);
      const r = await v.choices(key);
      assert.equal(r.more, 0);
      assert.equal(r.missing, q.missing[key] ?? 0, key);
      assert.deepEqual(choices(r), expected, key);
    }
    await v.close();
  }
  assert.deepEqual(checked, new Set(Object.values(cases.fields).flat()));
  for (const q of cases.menus) {
    const v = await suite(q);
    for (const [group, fields] of Object.entries(cases.fields)) {
      if (group === "lookup") continue;
      for (const field of fields) {
        const code = q[group + "Error"];
        if (code) {
          await assert.rejects(v.choices(field), { name: "UsageError", code });
          continue;
        }
        const r = await v.choices(field);
        assert.equal(r.more, 0);
        assert.equal(await v.count({ filter: field + " = missing" }), r.missing, field);
        for (const {value, count} of r.values) {
          const filter = ({ yes: field, no: "not " + field })[value] ?? field + " = " + JSON.stringify(value);
          assert.equal(await v.count({ filter }), count, filter);
        }
      }
    }
    await v.close();
  }
}));

function choices(r) {
  return r.range ? [r.range.from, r.range.to] : Object.fromEntries(r.values.map(x => [x.value, x.count]));
}

test("repeated roles, samples, sort, filters, empty and invalid questions", async () => {
  const people = cases.people;
  const v = await suite(people);
  for (const q of people.questions) await pairs(v, q);
  for (const q of people.choices) {
    const r = await v.choices(q.field);
    assert.deepEqual(q.missing ? r.missing : choices(r), q.missing ?? q.counts ?? q.range);
  }
  await v.close();
  const order = cases.ordered;
  for (const q of [order, order.again, order]) {
    const reader = await suite({ ...order, sample: q.sample });
    const {filter, order: sort, columns} = q;
    for (let i = 0; i < 2; i++) {
      const rows = await reader.rows({filter, order: sort, columns});
      assert.deepEqual(Object.keys(rows[0]), columns);
      assert.deepEqual(rows.map(r => Object.values(r)), q.rows);
    }
    await reader.close();
  }
  for (const q of [...cases.filters, cases.empty]) {
    await serve(replies(q.lookup ? q.folder + "/replies.json" : "states.json", q.requestTranscripts), async () => {
      const reader = await suite(q, !!q.lookup);
      await pairs(reader, q);
      await reader.close();
    });
  }
  const single = await suite({folder: "single-sample"});
  for (const { filter, code } of cases.errors) await assert.rejects(single.count({filter}), { code, name: "UsageError" });
  for (const q of cases.invalid) {
    const call = q.operation === "rows" ? single.rows({ columns: q.columns, order: q.order }) :
      q.operation === "choices" ? single.choices(q.field) : single.setNote(q.row, q.alt, "Review");
    await assert.rejects(call, { code: q.code });
  }
  await single.close();
});

async function pairs(reader, q) {
  const rows = await reader.rows({ filter: q.filter, columns: ["row", "alt"] });
  assert.deepEqual(rows.map(r => [r.row, r.alt]), q.expected, q.filter);
}

test("every diagram part names its variants within the selected rows", async () => {
  for (const {folder, circle} of cases.charts) {
    await serve(replies(folder + "/replies.json"), async server => {
      const v = await hgvs.openVcf(file(folder, "variants.vcf"), {
        ped: fs.existsSync(file(folder, "family.ped")) ? file(folder, "family.ped") : undefined,
        roles: circle === "tumor_normal" ? {tumor: "T1", normal: "N1"} : undefined,
      });
      if (circle === "family") assert.equal((await v.rows({filter: "new_in_child and well_read"}))[0].position, 100);
      if (circle) await v[diagrams[circle]]();
      assert.deepEqual(server.calls, []);
      for (const q of cases.within) {
        for (const kind of [circle, "shares", "effects"].filter(Boolean)) {
          const d = await v[diagrams[kind]]({within: q.filter});
          if (q.positions) {
            const rows = await v.rows({filter: (d.whole ?? d.total).filter, columns: ["position"]});
            assert.deepEqual(rows.map(r => r.position), q.positions);
          }
          for (const item of [d.whole, d.total, d.none, d.unsettled, d.passedTumorOnly, d.unknown,
            d.notCounted, ...(d.parts ?? d.bars)].filter(Boolean)) {
            assert.equal(await v.count({filter: item.filter}), item.count, item.filter);
          }
        }
      }
      await v.close();
    });
  }
});

function repeat(q) {
  const lines = read(q.file).trimEnd().split("\n");
  const [first, , last] = lines.splice(-3);
  return lines.join("\n") + "\n" + (first + "\n").repeat(q.repeatFirst) +
    (q.insert ? q.insert + "\n" : "") + (q.appendLast ? last + "\n" : "");
}

test("a failed save retains the note and an annotated copy keeps it private", t => serve(replies(), async server => {
  const dir = scratch(t);
  for (const q of [cases.note, cases.annotatedNote]) {
    const out = path.join(dir, "noted.vcf.gz");
    const source = path.join(dir, "source.vcf.gz");
    if (q.file) fs.writeFileSync(source, gzipSync(repeat(q)));
    const v = q.file ? await hgvs.openVcf(source) : await suite(q);
    await v.setNote(q.row, q.alt, q.text);
    assert.equal((await v.noteCounts()).unsaved, 1);
    const f = cases.failedSave;
    if (!q.file) {
      await assert.rejects(v.save(path.join(dir, f.directory, "out.vcf")), {code: f.code});
      assert.equal((await v.noteCounts()).unsaved, f.unsaved);
    }
    await v.save(out);
    assert.equal((await v.noteCounts()).unsaved, f.afterRetry);
    await v.close();
    const again = await hgvs.openVcf(out, offline);
    assert.deepEqual((await again.notes()).map(n => [n.row, n.alt, n.note, n.saved]), [[q.row, q.alt, q.text, true]]);
    await again.close();
    if (q.file) {
      assert.ok(gunzipSync(fs.readFileSync(out)).includes(q.gene));
      assert.ok(server.calls.some(c => c.path === "/annotate"));
      assert.ok(server.calls.every(c => !c.body.includes(q.text)));
    } else assert.deepEqual(server.calls, []);
  }
}));

test("both partners name PC", () => serve(replies("pc.json"), async () => {
  const v = await hgvs.openVcf(file("pc.vcf"));
  const rows = await v.rows({filter:"two_hits", columns:["row"]});
  assert.deepEqual(rows.map(r => r.partners.map(p => p.gene)), [["PC"], ["PC"]]);
  await v.close();
}));

test("two hits distinguish no and unknown", () => serve(replies(cases.twoHits.replies), async server => {
  const q = cases.twoHits;
  const v = await hgvs.openVcf(file(q.file));
  assert.equal((await v.choices("two_hits")).omitted, q.omitted);
  assert.equal((await v.familyCounts()).twoHitsOmitted, q.omitted);
  assert.deepEqual(server.calls, []);
  const rows = await v.rows({filter:"two_hits", columns:["row"]});
  assert.deepEqual(rows.map(r => r.partners), q.partners);
  const menu = await v.choices("two_hits");
  assert.deepEqual(choices(menu), {yes:q.yes, no:q.no});
  assert.equal(menu.missing, q.unknown);
  const counts = await v.familyCounts({within:"pass and two_hits"});
  assert.ok(counts.whole.filter);
  for (const part of [...counts.parts, ...counts.questions]) assert.equal(part.filter, "");
  const ask = counts.questions[3];
  assert.deepEqual([ask.id, ask.count, ask.unknown], ["two_hits", q.yes, q.unknown]);
  await v.close();
  const partners = [];
  for await (const r of hgvs.streamVcf(file(q.file), {filter:"pass and two_hits"})) {
    partners.push(r.alts[0].partners);
  }
  assert.deepEqual(partners, q.partners);
}));

test("stream gzip, a pipe, and annotated block gzip", t => serve(replies(), async server => {
  const q = cases.stream;
  const dir = scratch(t);
  const input = gzipSync(read(q.file));
  const source = path.join(dir, "genome.vcf.gz");
  fs.writeFileSync(source, input);
  const rows = [];
  for await (const r of hgvs.streamVcf(source, offline)) rows.push([r.row, r.chrom, r.pos, r.ref, r.alts[0].alt]);
  assert.deepEqual(rows, q.rows);
  const child = spawnSync(process.execPath, ["--input-type=module", "-e", `
    import {streamVcf} from "hgvs-sh";
    const rows = [];
    for await (const r of streamVcf("-", { lookup:false, filter:process.argv[1] })) rows.push(r.pos);
    console.log(JSON.stringify(rows));
  `, q.filter], {input, timeout: 15000});
  assert.equal(child.status, 0, String(child.stderr));
  assert.deepEqual(JSON.parse(child.stdout), q.positions);
  assert.deepEqual(server.calls, []);
  const out = path.join(dir, "out.vcf.gz");
  await hgvs.streamVcf(source, {filter:q.filter}).save(out);
  const lines = gunzipSync(fs.readFileSync(out)).toString().trimEnd().split("\n").filter(l => !l.startsWith("#"));
  assert.deepEqual(lines.map(l => l.split("\t").slice(0,7)), [q.saved]);
  assert.ok(lines[0].includes(q.gene));
}));

test("a broken row leaves the destination untouched, indexed reading continues", async t => {
  const q = cases.broken;
  const dir = scratch(t);
  const source = path.join(dir, "source.vcf"), out = path.join(dir, "out.vcf");
  fs.writeFileSync(source, repeat(q));
  fs.writeFileSync(out, q.destination);
  await assert.rejects(hgvs.streamVcf(source, offline).save(out),
    { name:"InvalidVcfError", code:q.code, firstUnfinished:q.firstUnfinished });
  assert.equal(fs.readFileSync(out,"utf8"), q.destination);
  assert.deepEqual(fs.readdirSync(dir).sort(), ["out.vcf","source.vcf"]);
  const v = await hgvs.openVcf(source, offline);
  assert.equal((await v.unreadable()).count, q.unreadable);
  assert.equal(await v.count({filter:q.after}), q.count);
  await v.close();
});

test(cases.noGnomad.how, async () => {
  const q = cases.noGnomad;
  await serve(() => ({status:q.status, body:q.reply}), async () => {
    const v = await hgvs.openVcf(file(q.file));
    await assert.rejects(v.count({filter:q.filter}), new RegExp(q.reply.error.code));
    await v.close();
  });
});

test("a held lookup can be retried and a stream delivers the good prefix", async t => {
  const q = cases.outage;
  const answer = replies();
  let down = true;
  await serve(call => down && call.path === "/annotate" && call.jsonBody.variants[0].includes(q.request)
    ? {status:q.status, body:q.reply} : answer(call), async ({url}) => {
    const client = hgvs.createClient({url, batchSize:q.batchSize, parallel:q.parallel, maxRetries:q.retries});
    const source = file(q.file);
    const dir = scratch(t);
    const v = await hgvs.openVcf(source, {client});
    const err = {name:"TransportError", firstUnfinished:q.firstUnfinished};
    await assert.rejects(v.count({filter:q.filter}), err);
    assert.equal((await v.progress()).held != null, q.held);
    await assert.rejects(hgvs.streamVcf(source, {client}).save(path.join(dir,"out.vcf")), err);
    assert.deepEqual(fs.readdirSync(dir), []);
    const stream = hgvs.streamVcf(source, {client});
    assert.equal((await stream.next()).value.pos, q.firstPosition);
    await assert.rejects(stream.next(), err);
    down = false;
    assert.equal(await v.count({filter:q.filter}), q.retryCount);
    assert.equal((await v.progress()).held != null, q.retryHeld);
    await v.close();
    client.close();
  });
});

function tables(q) {
  return ({method, path, jsonBody}) => {
    const r = service.tables.find(r => r.method === method && r.path === path);
    assert.deepEqual(jsonBody, q?.requests?.[path] ?? r.body ?? null);
    return {body:r.response};
  };
}

// Read the saved cells independently with the standard library available to the test runner.
function saved(name) {
  const run = spawnSync(process.platform === "win32" ? "python" : "python3", ["-c", `
import csv, json, sys, zipfile, xml.etree.ElementTree as ET
p = sys.argv[1]
if p.endswith(".xlsx"):
    xml = ET.fromstring(zipfile.ZipFile(p).read("xl/worksheets/sheet1.xml"))
    header, row = [{c.get("r")[:-1]: "".join(c.itertext()) for c in r.findall("{*}c")} for r in xml.iterfind(".//{*}row")]
    rows = [{name: row.get(k, "") for k, name in header.items()}]
elif p.endswith(".jsonl"):
    rows = [json.loads(line) for line in open(p)]
else:
    rows = list(csv.DictReader(open(p, newline=""), delimiter="," if p.endswith(".csv") else "\\t"))
print(json.dumps(rows if len(rows) == 1 else [r["hgvs_status"] for r in rows]))
`, name]);
  assert.equal(run.status, 0, String(run.stderr));
  return JSON.parse(run.stdout);
}

for (const ext of cases.tables.formats) {
  test("plan locally and save every " + ext + " cell", t => serve(tables(), async server => {
    const q = cases.tables;
    const pathIn = file("variants." + ext), out = path.join(scratch(t), "checked." + ext);
    const t1 = await hgvs.openTable(pathIn);
    assert.deepEqual((await t1.plan()).toSend.names, q.names);
    assert.deepEqual(server.calls, []);
    await t1.annotate();
    assert.equal((await t1.summary()).check, 1);
    assert.deepEqual((await t1.rows()).map(r => r.status), [q.status]);
    await t1.save(out);
    await t1.close();
    const [r] = saved(out);
    assert.deepEqual(new Set(Object.keys(r)), new Set([...q.header, ...q.added]));
    assert.deepEqual(q.header.map(k => r[k]), q.row);
    assert.deepEqual(q.added.slice(0,-1).map(k => String(r[k] ?? "")), q.expected);
    assert.ok(r[q.added.at(-1)].startsWith(q.releasePrefix));
    const t2 = await hgvs.openTable(pathIn, offline);
    assert.deepEqual((await t2.plan()).toSend.names, q.names);
    await assert.rejects(t2.annotate(), {name:"UsageError", code:q.disabled});
    await t2.close();
    assert.equal(server.calls.length, service.tables.length);
  }));
}

test("choose the sheet and columns, correct and restore a row, compare ClinVar", t => {
  const q = cases.tableChoices;
  return serve(tables(q), async server => {
    const name = path.join(scratch(t),"columns.csv");
    fs.writeFileSync(name, q.csv);
    const table = await hgvs.openTable(name, {assembly:q.assembly, headerRow:q.headerRow,
      geneColumn:q.gene, dnaColumn:q.dna, classColumn:q.class});
    assert.deepEqual((await table.plan()).toSend.names, q.names);
    assert.deepEqual((await table.correct(q.row, q.correction)).names, [q.correction]);
    assert.deepEqual((await table.restore(q.row)).names, q.names);
    assert.deepEqual(server.calls, []);
    await table.annotate();
    assert.deepEqual((await table.rows())[0].own, q.original);
    assert.deepEqual((await table.reasons()).map(r => [r.reason,r.count]), Object.entries(q.reasons));
    assert.deepEqual((await table.differences()).map(r => [r.row,r.own,r.clinvar]), q.differences);
    await table.close();
    const book = await hgvs.openTable(file("variants.xlsx"), {sheet:q.sheet, lookup:false});
    assert.deepEqual((await book.plan()).toSend.names, q.names);
    await book.close();
  });
});

test("repeating a question detects changed input", async t => {
  const q = cases.changed;
  for (const name of q.files) {
    const copy = path.join(scratch(t), name);
    fs.copyFileSync(file(name), copy);
    const vcf = name.endsWith(".vcf");
    const reader = await (vcf ? hgvs.openVcf : hgvs.openTable)(copy, offline);
    const ask = () => vcf ? reader.count() : reader.plan();
    await ask();
    fs.appendFileSync(copy, q.append + "\n");
    await assert.rejects(ask(), {code:q.code});
    await reader.close();
  }
});

test("a configured destination is fixed at open for all three readers", async () => {
  for (const kind of ["openVcf","openTable","streamVcf"]) {
    const table = kind === "openTable";
    const handler = table ? tables() : replies();
    for (const source of ["environment","configured","client","offline"]) {
      await withServer({handler}, first => withServer({handler}, async other => {
        process.env.HGVS_URL = source === "environment" ? first.url : other.url;
        hgvs.configure(source === "environment" ? undefined : { url: source === "configured" ? first.url : other.url });
        const client = hgvs.createClient({url:first.url, batchSize:1, parallel:1});
        try {
          const lookup = source !== "offline";
          const reader = await hgvs[kind](file(table ? "variants.csv" : "states.vcf"),
            {client:source === "client" || !lookup ? client : undefined, lookup});
          hgvs.configure({url:other.url});
          process.env.HGVS_URL = other.url;
          if (kind === "streamVcf") {
            const positions = [];
            for await (const row of reader) positions.push(row.pos);
            assert.deepEqual(positions, cases.frame.values.position);
          } else {
            const answer = table ? reader.annotate() : reader.count({filter:"gene = TP53"});
            if (!lookup) await assert.rejects(answer, hgvs.UsageError);
            else assert.equal(await answer, table ? undefined : 1);
          }
          await reader.close();
          assert.deepEqual(other.calls, []);
          if (!lookup) assert.deepEqual(first.calls, []);
          else {
            assert.ok(first.calls.length);
            if (!table) {
              const batches = first.calls.filter(c => c.path === "/annotate").map(c => c.jsonBody.variants);
              assert.deepEqual(new Set(batches.flat().map(s => s.replace(/\|GRCh38$/, ""))), new Set(Object.keys(json("states.json"))));
              if (source === "client") assert.ok(batches.every(b => b.length === 1));
            }
          }
        } finally {
          client.close();
          delete process.env.HGVS_URL;
          hgvs.configure();
        }
      }));
    }
  }
});

test("unsafe positions and row arguments cannot round silently", async t => {
  const name = path.join(scratch(t), "position.vcf");
  fs.writeFileSync(name, read("states.vcf").replace("100000001", "9007199254740993"));
  const v = await hgvs.openVcf(name, offline);
  await assert.rejects(v.rows({columns:["position"]}), RangeError);
  await assert.rejects(v.setNote(2 ** 53,"A","text"), RangeError);
  await v.close();
  await assert.rejects(hgvs.streamVcf(name, offline).next(), RangeError);
});

test("SIGINT stops for await after a delivered row", t => {
  const source = path.join(scratch(t), "big.vcf");
  fs.writeFileSync(source, repeat(cases.interrupt));
  const args = ["--input-type=module", "-e", `
    import assert from "node:assert/strict";
    import {streamVcf} from "hgvs-sh";
    const ac = new AbortController();
    process.once("SIGINT", () => ac.abort());
    let seen = 0;
    await assert.rejects(async () => {
      for await (const row of streamVcf(process.argv[1], {lookup:false, signal:ac.signal})) {
        if (++seen === 1) {
          assert.equal(row.pos, 100000001);
          if (process.platform === "win32") {
            const aborted = new Promise((resolve, reject) => {
              const timer = setTimeout(() => reject(new Error("Ctrl+C did not arrive")), 5000);
              ac.signal.addEventListener("abort", () => {
                clearTimeout(timer);
                resolve();
              }, {once:true});
            });
            console.log("ready");
            await aborted;
          } else {
            process.kill(process.pid, "SIGINT");
          }
        }
      }
    }, {name:"AbortError"});
    assert.ok(seen > 0 && ac.signal.aborted);
  `, source];
  const opts = {encoding:"utf8", timeout:15000};
  // Node's Windows process.kill terminates the target without delivering SIGINT.
  const child = process.platform !== "win32" ? spawnSync(process.execPath, args, opts) :
    spawnSync(process.env.HGVS_PYTHON, ["-c", `
import os, subprocess, sys
sys.path.insert(0, os.path.join(os.environ["HGVS_REPO_ROOT"], "sdk"))
from check_connect import CONSOLE, interrupt
with subprocess.Popen(sys.argv[1:], stdout=subprocess.PIPE, **CONSOLE) as child:
    try:
        assert child.stdout.readline().strip() == b"ready"
        interrupt(child.pid)
        assert child.wait(timeout=5) == 0
    finally:
        if child.poll() is None:
            child.kill()
`, process.execPath, ...args], opts);
  assert.equal(child.status, 0, child.stderr);
});

test("an interrupt discards staged bytes and keeps the indexed note", async t => {
  const q = cases.interrupt;
  const dir = scratch(t);
  const name = path.join(dir,"large.vcf"), out = path.join(dir,"kept.vcf");
  fs.writeFileSync(name, repeat(q));
  for (const opener of [hgvs.streamVcf, hgvs.openVcf]) {
    const v = await opener(name, offline);
    if (v.setNote) await v.setNote(q.row,q.alt,q.note);
    fs.writeFileSync(out,q.destination);
    const ac = new AbortController();
    let sent;
    const timer = setInterval(() => {
      if (!sent && fs.readdirSync(dir).some(n => n.endsWith(".tmp"))) {
        sent = performance.now();
        ac.abort();
      }
    },1);
    try { await assert.rejects(v.save(out,{signal:ac.signal}), {name:"AbortError"}); }
    finally { clearInterval(timer); }
    const elapsed = performance.now() - sent;
    t.diagnostic("save abort " + elapsed.toFixed(2) + " ms");
    assert.ok(elapsed < q.milliseconds);
    assert.equal(fs.readFileSync(out,"utf8"), q.destination);
    assert.deepEqual(fs.readdirSync(dir).sort(), ["kept.vcf","large.vcf"]);
    if (v.setNote) {
      assert.equal((await v.noteCounts()).unsaved,q.unsaved);
      const stale = new AbortController();
      assert.equal(await v.count({signal:stale.signal}),q.repeatFirst);
      const late = setInterval(() => {
        if (fs.readdirSync(dir).some(n => n.endsWith(".tmp"))) stale.abort();
      },1);
      try { await v.save(out); } finally { clearInterval(late); }
      assert.ok(stale.signal.aborted);
      const again = await hgvs.openVcf(out,offline);
      assert.equal((await again.notes())[0].note,q.note);
      await again.close();
    }
    await v.close();
  }
});

test("abort a pending table lookup and repeat it on the same handle", async t => {
  const q = cases.tableInterrupt;
  const ac = new AbortController();
  const answer = tables();
  await serve(async call => {
    if (!ac.signal.aborted && call.path === q.stall) {
      ac.abort();
      await new Promise(resolve => setTimeout(resolve,150));
    }
    return answer(call);
  }, async () => {
    const v = await hgvs.openTable(file(q.file));
    await assert.rejects(v.annotate({signal:ac.signal}), {name:"AbortError"});
    assert.deepEqual((await v.plan()).toSend.names,cases.tables.names);
    await v.annotate();
    const out = path.join(scratch(t),"checked.csv");
    await v.save(out);
    assert.equal(saved(out)[0].hgvs_status,cases.tables.status);
    await v.close();
  });
});

test("cancel conversion and retry a completed table save", t => serve(tables(), async () => {
  const q = cases.tableInterrupt;
  const dir = scratch(t);
  const source = path.join(dir,"many.csv"), out = path.join(dir,"checked.csv");
  for (const [size,op] of [[q.readRows,"rows"],[q.saveRows,"save"]]) {
    fs.writeFileSync(source,"Gene,cDNA\n" + "KRAS,c.34G>A\n".repeat(size));
    const table = await hgvs.openTable(source);
    const ac = new AbortController();
    if (op === "save") await table.annotate();
    let sent;
    const timer = setTimeout(() => { sent = performance.now(); ac.abort(); },op === "save" ? 2 : 30);
    const call = op === "save" ? table.save(out,{signal:ac.signal}) : table.rows({signal:ac.signal});
    try { await assert.rejects(call,{name:"AbortError"}); } finally { clearTimeout(timer); }
    const elapsed = performance.now()-sent;
    t.diagnostic(op + " abort " + elapsed.toFixed(2) + " ms");
    assert.ok(elapsed < q.milliseconds);
    if (op === "save") {
      assert.ok(!fs.existsSync(out));
      await table.save(out);
      assert.deepEqual(saved(out), Array(size).fill(cases.tables.status));
    } else assert.equal((await table.rows()).length, size);
    await table.close();
  }
}));

test("the public Rust reader methods and choices all have a spelling", async () => {
  const common = {
    open_with_cancel: "signal at open", read_with_cancel: "path or stream stdin",
    with_cancel: "signal on the operation",
  };
  const src = fs.readFileSync(path.join(repoRoot(), "sdk/typescript/src/files.ts"), "utf8");
  for (const [module, name, reader, excluded] of [
    ["vcf", "Vcf", await hgvs.openVcf(file("states.vcf"), offline), {
      open_named: "command display name", diagram: "four named diagram calls",
      diagrams: "command report collecting all four",
      why: "command report explaining a filtered variant",
    }],
    ["vcf_stream", "VcfStream", hgvs.streamVcf(file("states.vcf"),offline), {
      read: "use - for stdin", source: "command metadata", header_mut: "command header edits",
      cast: "command role resolution", process: "command output callbacks",
    }],
    ["table", "Table", await hgvs.openTable(file("variants.csv"), offline), {
      read: "tables take a path", plan_for: "client at open",
      annotate_with: "command progress callback", page: "rows collects pages",
    }],
  ]) {
    const rust = fs.readFileSync(path.join(repoRoot(),"crates/hgvs-sdk/src/client",module + ".rs"),"utf8");
    const blocks = [...rust.matchAll(new RegExp("^impl " + name + " \\{(.*?)^\\}", "gms"))].map(m => m[1]).join("");
    const methods = [...blocks.matchAll(/^    pub fn (\w+)/gm)].map(m => m[1]);
    const opts = ["FileOptions", name === "VcfStream" ? "StreamOptions" : name + "Options"]
      .map(type => src.match(new RegExp("interface " + type + "[^{]*\\{(.*?)^\\}", "ms"))[1]).join("");
    const omitted = methods.filter(m => {
      const key = m.replace(/^with_client$/, "client").replace(/_(\w)/g, (_,c) => c.toUpperCase());
      return m !== "open" && typeof reader[key] !== "function" && !opts.includes(key + "?");
    });
    assert.deepEqual(omitted.sort(), Object.keys({...common, ...excluded}).sort(), name);
    await reader.close();
  }
});

test("two calls, a stale signal, a copy and disposal", async () => {
  const v = await hgvs.openVcf(file("states.vcf"),offline);
  assert.throws(() => structuredClone(v), {name:"DataCloneError"});
  assert.throws(() => JSON.stringify(v), /copy/);
  const ac = new AbortController();
  const first = v.count({ signal: ac.signal, filter:"pass" });
  await assert.rejects(v.count(), /busy/);
  await assert.rejects(v.close(), /busy/);
  assert.equal(await first, 1);
  const second = v.count();
  ac.abort();
  assert.equal(await second, 3);
  await v[Symbol.asyncDispose]();
  await v.close();
  await assert.rejects(v.rows(), /closed/);
  const stream = hgvs.streamVcf(file("states.vcf"),offline);
  const next = stream.next();
  await assert.rejects(stream.next(), /previous/);
  assert.equal((await next).value.pos, cases.stream.rows[0][2]);
  await stream.return();
  await assert.rejects(stream.next(), /closed/);
});

test("garbage collection and shutdown warn once, only for unsaved notes", t => {
  const out = path.join(scratch(t), "saved.vcf");
  for (const mode of ["gc", "exit", "close", "immediate", "saved", "warning"]) {
    const child = spawnSync(process.execPath, ["--expose-gc", "--input-type=module", "-e", `
      import * as h from "hgvs-sh";
      const [name,out,mode] = process.argv.slice(1);
      let v = await h.openVcf(name,{lookup:false});
      await v.setNote(1,"T","PRIVATE");
      if (mode === "saved") await v.save(out);
      if (mode === "close") await v.close();
      if (mode === "immediate") { await v.close(); process.exit(0); }
      if (mode === "gc") {
        const ref = new WeakRef(v);
        v = null;
        for (let i=0;i<8;i++) { await new Promise(setImmediate); global.gc(); }
        if (ref.deref()) throw Error("reader retained");
        console.error("collected");
      }
      if (mode === "warning") {
        process.emitWarning = () => { throw Error("warning"); };
        try { try { throw Error("original"); } finally { await v.close(); } }
        catch (e) { if (e.message !== "original") throw e; }
      }
    `, file("states.vcf"),out,mode], {encoding:"utf8",timeout:15000});
    assert.equal(child.status,0,child.stderr);
    assert.equal(child.stderr.match(/unsaved/g)?.length ?? 0, ["saved","warning"].includes(mode) ? 0 : 1, child.stderr);
    assert.ok(!child.stderr.includes("PRIVATE"));
    if (mode === "gc") assert.match(child.stderr,/unsaved[\s\S]*collected/);
  }
});

test("a worker may end or be terminated with an open reader", async () => {
  const { Worker } = await import("node:worker_threads");
  const { once } = await import("node:events");
  for (const end of ["normal","terminate","running"]) {
    const worker = new Worker(new URL("./worker.mjs",import.meta.url), {
      workerData:{mode:"file", path:file("states.vcf"), hold:end !== "normal", running:end === "running"},
    });
    const exited = once(worker,"exit");
    const [message] = await once(worker,"message");
    assert.equal(message,3);
    if (end !== "normal") await worker.terminate();
    assert.deepEqual(await exited,[end === "normal" ? 0 : 1]);
  }
});

async function responsive(t, run) {
  let last = performance.now(), worst = 0, ticks = 0;
  const tick = () => {
    const now = performance.now();
    worst = Math.max(worst,now-last-10);
    last = now;
    ticks++;
  };
  const timer = setInterval(tick,10);
  try {
    await run();
    tick();
  } finally { clearInterval(timer); }
  t.diagnostic("worst 10 ms timer delay " + worst.toFixed(2) + " ms");
  assert.ok(ticks > 1);
  assert.ok(worst <= 50);
}

test("large ClinVar differences leave the loop responsive", t => serve(tables(cases.tableChoices), async () => {
  const q = cases.tableChoices, n = 250_000;
  const name = path.join(scratch(t),"many.csv");
  fs.writeFileSync(name,q.csv + (q.original.join(",") + "\n").repeat(n-1));
  const table = await hgvs.openTable(name, {assembly:q.assembly, headerRow:q.headerRow,
    geneColumn:q.gene, dnaColumn:q.dna, classColumn:q.class});
  await table.annotate();
  assert.equal((await table.summary()).differ,n);
  const ac = new AbortController();
  let sent;
  const timer = setTimeout(() => { sent = performance.now(); ac.abort(); }, 20);
  try { await assert.rejects(table.differences({signal:ac.signal}), {name:"AbortError"}); }
  finally { clearTimeout(timer); }
  const delay = performance.now() - sent;
  t.diagnostic("differences abort " + delay.toFixed(2) + " ms");
  assert.ok(delay <= 50);
  let changes;
  await responsive(t, async () => { changes = await table.differences(); });
  assert.equal(changes.length,n);
  for (const [i, change] of changes.entries()) {
    assert.equal(change.row,q.row + i);
    assert.equal(change.own,q.differences[0][1]);
    assert.equal(change.clinvar,q.differences[0][2]);
  }
  await table.close();
}));

test("a million rows leave the loop responsive, including conversion", async t => {
  const n = 1_000_000;
  const source = path.join(scratch(t),"million.vcf");
  fs.writeFileSync(source,repeat({...cases.interrupt, repeatFirst:n}));
  await responsive(t, async () => {
    const v = await hgvs.openVcf(source,offline);
    assert.equal(await v.count(),n);
    const rows = await v.rows({columns:["row","position"]});
    assert.equal(rows.length,n);
    assert.deepEqual(rows.at(-1),{row:n,position:100000001});
    await v.close();
  });
});

test("late abort reports the edit that determines the next search", async t => {
  const source = path.join(scratch(t),"edits.csv");
  fs.writeFileSync(source,"Gene,cDNA\nBRAF,c.22A>T\n");
  const initial = "BRAF c.22A>T", changed = "TP53 c.77G>T";
  for (const restore of [false,true]) {
    await serve(call => call.path === "/info" ? {body:json(service.vcf.info)} :
      {status:503,body:cases.outage.reply}, async server => {
      const sheet = await hgvs.openTable(source);
      await sheet.plan();
      if (restore) await sheet.correct(2,changed);
      const before = restore ? changed : initial, after = restore ? initial : changed;
      const edit = signal => restore ? sheet.restore(2,{signal}) : sheet.correct(2,changed,{signal});
      await assert.rejects(edit(AbortSignal.abort()),{name:"AbortError"});
      assert.deepEqual((await sheet.plan()).toSend.names,[before]);
      const ac = new AbortController();
      const pending = edit(ac.signal);
      await new Promise(setImmediate);
      // Give Rust time to finish before JS can poll for its reply.
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,25);
      ac.abort();
      const [result] = await Promise.allSettled([pending]);
      const expected = result.status === "fulfilled" ? after : before;
      if (result.status === "fulfilled") assert.deepEqual(result.value.names,[after]);
      else assert.equal(result.reason.name,"AbortError");
      const names = (await sheet.plan()).toSend.names;
      await sheet.annotate().catch(() => {});
      const request = server.calls.find(c => c.path === "/search");
      assert.deepEqual([names,request?.jsonBody.variants],[[expected],[expected]]);
      await sheet.close();
    });
  }
});

test("another loop cannot take a row from a paused stream", async () => {
  const stream = hgvs.streamVcf(file("states.vcf"),offline);
  const first = [], second = [];
  for await (const row of stream) {
    first.push(row.pos);
    if (first.length === 1) {
      await assert.rejects(async () => {
        for await (const stolen of stream) second.push(stolen.pos);
      },hgvs.UsageError);
    }
  }
  assert.deepEqual(second,[]);
  assert.deepEqual(first,cases.frame.values.position);
  const empty = hgvs.streamVcf(file("states.vcf"),{...offline,filter:"position = 99"});
  assert.deepEqual(await empty.next(),{done:true,value:undefined});
});

for (const [field,bad] of [["position","10000000000000001"],["quality","10000000000000001"],["quality","1e16"],["quality","-1e16"]]) {
  test("unsafe range and column " + field + " " + bad, async t => {
    const name = path.join(scratch(t),"unsafe.vcf");
    const lines = read("states.vcf").split("\n");
    const record = lines[3].split("\t");
    record[2] = "1234567890123456789";
    const index = field === "quality" ? 5 : 1;
    for (const value of [bad,"9007199254740991"]) {
      record[index] = value;
      fs.writeFileSync(name,[...lines.slice(0,3),record.join("\t"),""].join("\n"));
      const v = await hgvs.openVcf(name,offline);
      try {
        if (value === bad) {
          await assert.rejects(v.choices(field), RangeError);
          for (const columns of [[field],["id",field]]) await assert.rejects(v.rows({columns}),RangeError);
          if (index === 1) await assert.rejects(hgvs.streamVcf(name,offline).next(),RangeError);
        } else {
          assert.deepEqual(choices(await v.choices(field)),[Number.MAX_SAFE_INTEGER,Number.MAX_SAFE_INTEGER]);
          assert.deepEqual(await v.rows({columns:["id",field]}),[{id:record[2],[field]:Number.MAX_SAFE_INTEGER}]);
        }
      } finally { await v.close(); }
    }
    record[index] = bad;
    fs.writeFileSync(name,[...lines.slice(0,3),record.join("\t"),lines[4],""].join("\n"));
    const mixed = await hgvs.openVcf(name,offline);
    try { await assert.rejects(mixed.choices(field),RangeError); }
    finally { await mixed.close(); }
  });
}

test("unsafe numbers in a streamed answer do not depend on the ID", t => serve(call => {
  const response = replies()(call);
  if (call.path === "/annotate") response.body.results[0].future = { nested:[1e25] };
  return response;
}, async () => {
  const s = hgvs.streamVcf(file("states.vcf"));
  await assert.rejects(s.next(),RangeError);
}));

test("waiting calls abort without writing, even behind a large index", async t => {
  const dir = scratch(t);
  const big = path.join(dir,"big.vcf"), out = path.join(dir,"out.vcf");
  fs.writeFileSync(big,repeat({...cases.interrupt,repeatFirst:1_000_000}));
  const child = spawnSync(process.execPath,["--input-type=module","-e",`
    import assert from "node:assert/strict";
    import fs from "node:fs";
    import * as h from "hgvs-sh";
    const [big,small,out] = process.argv.slice(1);
    const a = await h.openVcf(big,{lookup:false});
    const b = await h.openVcf(small,{lookup:false});
    const busy = a.rows({columns:["position"]});
    await new Promise(resolve => setTimeout(resolve,10));
    for (const call of [o=>b.setNote(1,"T","late",o),o=>b.save(out,o),o=>b.count(o)]) {
      const ac = new AbortController();
      const waiting = call({signal:ac.signal});
      await Promise.resolve();
      const start = performance.now();
      ac.abort();
      await assert.rejects(waiting,{name:"AbortError"});
      assert.ok(performance.now()-start < 50);
    }
    assert.equal((await busy).length,1_000_000);
    assert.deepEqual(await b.notes(),[]);
    assert.ok(!fs.existsSync(out));
    assert.equal(await b.count(),3);
    await a.close();
    await b.close();
  `,big,file("states.vcf"),out], {encoding:"utf8",timeout:30000});
  assert.equal(child.status,0,child.stderr);
});

test("wide tables with long text IDs leave timers responsive", async t => {
  const name = path.join(scratch(t),"wide.csv");
  const extra = Array.from({length:255},(_,i) => "col" + i);
  const cells = ["KRAS","c.34G>A","1234567890123456789",...extra.slice(1)];
  fs.writeFileSync(name,["Gene","cDNA",...extra].join(",")+"\n"+(cells.join(",")+"\n").repeat(8192));
  const table = await hgvs.openTable(name,offline);
  await table.plan();
  const ac = new AbortController();
  const started = performance.now();
  const timer = setTimeout(() => ac.abort(),10);
  try { await assert.rejects(table.rows({signal:ac.signal}),{name:"AbortError"}); }
  finally { clearTimeout(timer); }
  const elapsed = performance.now() - started;
  t.diagnostic("wide table interrupt including scheduled wait " + elapsed.toFixed(2) + " ms");
  assert.ok(elapsed - 10 <= 50);
  let rows;
  await responsive(t, async () => { rows = await table.rows(); });
  assert.equal(rows.length,8192);
  for (const row of rows) assert.deepEqual(row.own,cells);
  await table.close();
});

test("a late abort cannot hide a completed note or save", async t => {
  const dir = scratch(t);
  const out = path.join(dir,"copy.vcf");
  const v = await hgvs.openVcf(file("states.vcf"),offline);
  for (const start of [signal => v.setNote(1,"T","Review",{signal}), signal => v.save(out,{signal})]) {
    const ac = new AbortController();
    const call = start(ac.signal);
    await new Promise(setImmediate);
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,25);
    ac.abort();
    await call;
  }
  assert.equal((await v.noteCounts()).unsaved,0);
  const saved = await hgvs.openVcf(out,offline);
  assert.deepEqual((await saved.notes()).map(n => [n.row,n.alt,n.note]),[[1,"T","Review"]]);
  await saved.close();
  await v.close();
});

test("an unsafe position preserves preceding stream rows and fails on a note", async t => {
  const source = path.join(scratch(t),"prefix.vcf");
  fs.writeFileSync(source,read("states.vcf").replace("100000002","10000000000000001"));
  const stream = hgvs.streamVcf(source,offline);
  assert.equal((await stream.next()).value.pos,100000001);
  await assert.rejects(stream.next(),RangeError);
  const v = await hgvs.openVcf(source,offline);
  await v.setNote(2,"C","Review");
  await assert.rejects(v.notes(),RangeError);
  await v.setNote(2,"C","");
  await v.close();
});

test("the plan names the rs column and the parts of the address", async t => {
  const name = path.join(scratch(t), "numbers.tsv");
  fs.writeFileSync(name, "DNA\trs_id\tChr\tPos\tRef\tAlt\nNM_004333.6:c.1799T>A\t\t\t\t\t\n\trs6025\t1\t169549811\tC\tG\n");
  const table = await hgvs.openTable(name, offline);
  const plan = await table.plan();
  await table.close();
  assert.deepEqual(plan.tables[0].columns.map(col => [col.use, col.heading]),
    [["dna", "DNA"], ["rs", "rs_id"], ["place", "Chr"], ["place", "Pos"], ["place", "Ref"], ["place", "Alt"]]);
  assert.deepEqual(plan.toSend.names, ["NM_004333.6:c.1799T>A", "1-169549811-C-G rs6025"]);
});

test("the plan names the star column and keeps pairs local", async t => {
  const name = path.join(scratch(t), "stars.tsv");
  fs.writeFileSync(name, "Gene\tAllele\nCYP2C9\t*3\nCYP2C9\t*1/*3\n");
  const first = await hgvs.openTable(name, offline);
  assert.equal((await first.plan()).toSend.starNames, 0);
  await first.close();
  const table = await hgvs.openTable(name, {...offline, dnaColumn: "Allele"});
  const plan = await table.plan();
  await table.close();
  assert.deepEqual(
    plan.tables[0].columns.map(col => [col.use, col.heading]),
    [["gene", "Gene"], ["star", "Allele"]],
  );
  assert.equal(plan.toSend.starNames, 1);
  assert.deepEqual(plan.toSend.names, ["CYP2C9*3"]);
});
