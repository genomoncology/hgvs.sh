# Check a table in a web page

`https://hgvs.sh` isn't live yet, so set `service` in the example below to the address of a service you can use (just as `HGVS_URL` selects one for the command).

This package runs `hgvs table` in a browser. It takes an Excel, CSV or TSV file or a pasted table, says what would be sent before anything is, hands out the requests one after the other, and gives the same file back with the command's columns behind it. That file is the command's, byte for byte, but for the advice in its notes: a page says "choose GRCh37 as its genome build" where the command says "add --assembly GRCh37". And if no variant in the table can be read, the package has no question for the service. So the file doesn't say which data the service has, as the command's does. It has no user interface.

It is three files: `hgvs-table.js` for the page, `hgvs-table-worker.js`, and `hgvs-table.wasm`, the same Rust code as the command. `hgvs-table.d.ts` describes every call. Serve them from one folder.

```js
import { openTable } from "./hgvs-table.js";

const service = "https://hgvs.sh";
const table = await openTable(file);
let plan = await table.plan();
if (plan.tables[0].missing === "gene") plan = await table.plan({ tables: [{ on: "KRAS" }] });
const { says, tables, texts } = await table.question(service);
const firstPage = await table.pending(0, 50);
// Show says, tables[0].stays and firstPage. Let the person scroll through all texts before agreeing.
await table.agree();

for (let ask; (ask = await table.nextLookup()); ) {
  try {
    const got = await fetch(service + ask.path, {
      method: ask.method,
      headers: ask.body && { "Content-Type": "application/json" },
      body: ask.body,
    });
    await ask.reply(got.status, await got.text(), got.headers.get("Retry-After"));
  } catch (error) {
    await ask.failed();
  }
}

const [first] = await table.reasons(); // { reason: "no_gene", count: 118, settledBy: "on", … }
const { rows } = await table.rows({ reason: first?.reason, count: 10 });
const { bytes } = await table.save();
```

## What leaves the browser

Nothing, unless the page sends it. The WebAssembly module has no imports, so it can't reach anything at all, and the build fails if it ever gets one. A request holds genes, transcripts, changes, places and the genome build, if the table or a person names it. Each is written anew from what was read, so no other word of a cell can be in it, and no other word of a heading, no classification and no name of a file or a sheet.

`pending(start, count)` gives up to `count` pairs of `assembly` and `text`, starting at zero. Use `texts` from the resolved question as the total. Ask again after a change or a lookup. Failed names are included even before `retry()`. Keep the sentences in `says` beside the list because further questions depend on the answers.

`question()` has the sentences to show a person first, and `agree()` is their yes. `nextLookup` gives no request that nobody said yes to and rejects with `not_agreed`. So after another choice it asks again if something new would go out, and otherwise not. If nothing is left to ask, it gives nothing, and there is no reason to contact the service.

`Plan.toSend` counts what goes out first, and `Plan.tables[].notSent` lists the columns that nothing is sent from. `leftOut` has those with other changes or places, which are never looked up. The finished table's remarks say what came of comparing them. Show them, because a person may want another one looked up. What follows depends on the answers. `toSend.later` says at most how much.

## Several tables in a sheet

Tables that stand below each other are found on their own, and every choice holds for one of them. One that needs a choice says so in `missing`, and stops no other. The command stops there, because a script must not go on with half a file.

## When the service fails

All answers stay. `nextLookup` waits a little longer after each failure and gives the same texts again, and after five in a row it rejects with `service_failed`. The next call goes on where it stopped. `progress().waiting` says why nothing is sent and when it goes on. `stop()` is for a person who doesn't want to wait for a request.

If the service gets other data in the middle, all is asked again, so that no table mixes two releases.

`save()` works at any time. A row about which not everything was asked says so in its note, its status is never `ok`, and a last row below the table counts them.

## Corrections

`correct(row, text)` reads another text for one row. `agree(row)` is the yes to that one text beside what the row itself says, and `nextLookup({ row })` gives only what it needs. If the name takes a gene from another row, or from a column that nobody said yes to, `nextLookup` rejects with `not_agreed`, and `question()` has the whole name as its example. The person's cell stays as it is. The note of the row says that a person corrected it and to what, also in the saved file.

`written()` has every correction, on all sheets. A file holds those of the sheet that is read, in the rows that are read, and `isSaved` says whether one is among them. Call `takeFile()` when the person has the file from `save()`. Then `isUnsaved` says whether something is lost if they leave.

## Size and time

`hgvs-table.wasm` has 3,123 kB, 1,161 kB with gzip and 885 kB with Brotli. The two scripts have 11 kB. Serve them compressed.

The work runs in a worker, so a page never freezes. It goes in steps of 500 rows, and between two of them the worker answers the page. For a table of 100,000 rows with as many variants, on an Apple M5, all steps together take about 13 seconds, without the time of the service. The longest single step takes 0.6 seconds for CSV and 1.3 for Excel. These are the ones that write the finished file and read it again. All others take under 0.6 seconds.

## Build it

```sh
python3 release/build_web.py OUT_DIR table
```

It prints the SHA-256 of each file.

## Content security policy

The page needs `script-src` and `worker-src` for the two scripts. The policy that comes with `hgvs-table-worker.js` needs `'wasm-unsafe-eval'` in `script-src` and your own origin in `connect-src`.
