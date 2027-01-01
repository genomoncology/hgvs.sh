# Read and filter a VCF in a web page

`https://hgvs.sh` isn't live yet, so point the `fetch` URL in the example below at a service you can use (just as `HGVS_URL` selects one for the command).

This package runs the reader and the filter of `hgvs vcf` in a browser. It takes plain, gzip and block gzip files, shows the first rows while the rest is read, and saves what the command would write. It has no user interface.

It is three files: `hgvs-vcf.js` for the page, `hgvs-vcf-worker.js`, and `hgvs-vcf.wasm`, the same Rust code as the command. `hgvs-vcf.d.ts` describes every call. Serve them from one folder.

```js
import { openVcf } from "./hgvs-vcf.js";

const vcf = await openVcf(file, {
  filter: 'pass and depth >= 20 and clinvar has "Pathogenic"',
  onProgress: ({ results, variants }) => console.log(`${results} of ${variants}`),
});

// Once every row is read, send what the filter needs to know, one batch after the other.
await vcf.read;
for (let batch; (batch = await vcf.nextLookup(200)); ) {
  try {
    const reply = await fetch("https://hgvs.sh/annotate", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: batch.body,
    });
    await batch.reply(reply.status, await reply.text(), reply.headers.get("Retry-After"));
  } catch (error) {
    await batch.failed(error.message);
  }
}

const { header, entries } = await vcf.page(0, 25);
```

`nextLookup` gives null when there is nothing to send now. Ask again after you show another page, after you start to save, and when `onProgress` is called: it is called only when something has changed.

If the first sample in file order will do, use `openVcf(file, { columns: ["position", "depth"], firstSample: true })`. Without that option, a column, filter or sort that needs one of several samples gets `sample_needed` unless `sample`, the header, a PED file or a role settles the choice. An explicit choice still wins. The option leaves build and role conflicts for you to resolve. For a file without roles, `(await vcf.shareBars()).sample` names the chosen sample. Give the option again on a new question if you want the same fallback.

## Changing the question

Progress (including `read` and the answer to `ask`) and each page of rows carry `question`, the very object you passed to `openVcf` or `ask`. Either can be asked again, because `ask` leaves out `onProgress`, and `assembly` and `overHeader` if they are as the file was opened. Another value for those two is refused: open the file again. Use a fresh object for each change and leave it unchanged. Progress can come before the answer. If the reader refuses an `ask`, `error.question` is the question still in force, even if its answer is on the way. Keep the words and rows together:

```js
const wanted = { filter: "depth >= 20" };
const progress = await vcf.ask(wanted);
const rows = await vcf.page(0, 25);
if (rows.question === progress.question) show(rows.question.filter, progress.results, rows.entries);
```

## A viewer’s question

`viewerWords()` gives the column lists, labels and explanations. `presentVariant({ shares: [0.00997] })` gives `["just under 1%"]` in `percent`. Supply chromosome, position, assembly and people for copy wording.

If you already have the parsed `/annotate` reply for one variant with the full `gnomad` field, call `await vcf.presentFrequency(reply)` on the open reader. It uses the same worker and makes no request. For `seen`, `most`, `group`, `read` and `any` give the text of `gnomad_max_af`, `gnomad_max_group`, `gnomad_max_an` and `gnomad_any_group`. An empty cell is `""`. For other known statuses you get the result of `presentVariant({ gnomad: status })`, including `frequencyExplanation` for `zero` and `not_seen`. A mitochondrial answer, an unknown status or an unreadable reply gives `null`.

For the Highest frequency column, pass `gnomad`, `gnomad_any_group_af` and `gnomad_any_group` as `gnomad`, `anyGroupAf` and `anyGroup`. Omit missing values. For example, `(await presentVariant({ gnomad: "seen", anyGroupAf: 0.0053, anyGroup: "asj" })).common` gives `0.53%*`. Use `(await viewerWords()).frequencyStar` for the explanation. In an opened row, show `frequencyExplanation` from `presentVariant` when present. It explains why gnomAD reports “Not seen” or “Zero copies”. Filter and sort by `gnomad_any_group_af` to keep the full precision.

```js
const first = await stepView({ file: "family.vcf", people: { child: "C", father: "F", mother: "M" } },
  { type: "type", text: "depth >= 20" });
const next = await stepView(first.view, { type: "share", id: "45-64%" });
```

Keep `next.view` locally. Show `view.draft?.text ?? view.own` in the box. An unfinished line has a reason in `draft` and the last readable question stays active. Added conditions, groups, parts and bars stay separate from the typed text. Use `filter` with the same people, sample, sort and build in the reader. Show `command` when available and `noCommand` otherwise. A build that lacks a field gives `error` and keeps the choices. Pass the service’s `capabilities` for that build to the reader too. Set `combinations` in them to `clinvar_combinations` of its `/info`. Else the reader calls no variant “No record”, because ClinVar may have it in another record.

Start with `fileId` from the open reader. Pass its progress to `stepView(next.view, { type: "show" }, progress)` for the conditions and exact counts where known. Remove by index in that list. Parts, bars, opening a row and visiting a different list push a step. Switching rows and editing replace the current step. Removing a part or bar goes back only when the result is the whole preceding state. Use `back` and `forward` to revisit saved states. Apply `history` to the screen’s own navigation.

For a tumor or normal, pass `alleleFraction` and `depth` to `presentVariant` for the share of reads. A positive depth with no share gives “Not counted”.

## Families and tumors

```js
const vcf = await openVcf(file, { ped: await pedFile.text(), filter: "genotype = het and father.genotype = ref" });
vcf.people; // [{ role: "child", sample: "KID", sex: "female", source: "ped", inUse: true }, …]
await vcf.ask({ roles: { child: "KID", father: "DAD" }, filter: "father.alt_reads = 0" });
```

`vcf.people` says who is who in the file, also when the question reads nobody's values, so that a page can show what the header says. `roles` and `ped` belong to a question, as `sample` does, so give them with each one. A question that names a role that nobody filled is refused with the code `role_needed` and the file's samples, and one whose `roles`, `ped` and header don't agree with `role_conflict`. The values of everybody whose role is known when the file opens are kept, so a question about them doesn't read the file again. Another `sample`, or roles that come later, do.

- **Several children:** a PED file with two children says nothing about which one is meant. `vcf.children` has all of them, with the sex and `affected` if the PED file says so. Let the person choose, and ask again with `roles: { child }`. The parents and the sex then come from the PED file.
- **A person corrects who is who:** `roles: { child: "KID", father: "MAN", overrule: true }` counts whatever the PED file and the header say. They still fill in the mother and the sex. `vcf.overruled` then says what doesn't count any more, such as another father, another sex, or the whole PED file if it is about another family. Show it, so that nobody forgets that a file says otherwise.
- **Your own words:** every message about people also comes as data, in `error.why`, with a code and every name in it. `vcf.unclear` has the same for each role that a source says something about and that nobody has.

`new_in_child`, `both_copies`, `x_from_mother` and `well_read` ask about a child and both parents at once. `Progress.notes` then has the command's sentences about the family, and `Progress.summary.family` its counts: `places_checked`, `places_not_inherited`, `rows_not_well_read` and `rows_without_a_reading`. `not_inherited` says what they mean: `none`, `few`, `many` or `unsure`. With `many`, more than one place in 20 and at least five can't come from these parents, so ask the person to check who is who. With `unsure`, too few places could be checked to say anything about the parents. In a file with one gene or a small stretch, `none` and `few` don't show that the parents fit either, because neighbors are inherited together.

**Several questions at a glance.** `counts` says what each of several filters would find, and changes nothing on screen:

```js
const [fresh, both] = await vcf.counts(["new_in_child", "both_copies"], { within: "pass" });
fresh.results; // as many variants as ask({ filter: "(pass) and (new_in_child)" }) would list
fresh.unknown; // nobody can judge these
fresh.rowsNotWellRead; // rows of the results where one of the three was read badly
```

`within` holds for each of them, so a filter that a person set for the whole file belongs there. A question that can't be asked has an `error` in its place, for example because nobody is the mother. The answer comes at once, also when a filter needs lookups. Then that filter has `{ toLookUp, soFar }` in place of the numbers: `toLookUp` says how many variants wait, and `soFar` holds the numbers without them. Don't show those as the count. Send the lookups with `nextLookup` as always, and call `counts` again whenever `Progress.countsToLookUp` changes, until every filter has its numbers.

When a lookup fails, choices, counts and diagrams still include the results they could read. Check `failed` on each result (inside `soFar` while waiting) for the number of failed lookups. It is absent when zero and on menus like position that need no lookup.

**Circles and charts.** `familyCounts`, `tumorNormalCounts`, `shareBars` and `effectBars` count the circle parts and chart bars without disturbing the rows on screen. Each nonempty filter lists exactly the alleles counted beside it. With `two_hits`, only `whole` and `total` keep their filters because another condition would retest both partners.

A plain reading in `within` follows the selected sample. For example, with the mother selected, `depth >= 10` appears as `mother.depth >= 10` in the returned filters. If the sample has no role, the field stays plain. Replay the filter with the same sample. With no selection or the default child selected, each diagram uses its own subject, including the tumor in a file with both.

The circles still count every variant that passes the filter, including `none` for variants nobody carries. Both bar charts count variants carried by the child or tumor, or by the selected or sole sample without roles. They return `sample` and `total: { count, filter }`. When a file has both a family and a tumor, pass `{ who: "child" }` or `{ who: "tumor" }`. Omitting `who` gives `sample_needed` / `child_or_tumor`.

```js
const circles = await vcf.familyCounts({ within: "pass" });
circles.whole; // { count, filter } for every variant within "pass"
circles.parts; // the seven parts, each with { id, count, filter }
circles.unsettled; // variants whose genotypes can't be settled
circles.none; // variants carried by nobody in the family (or neither, for tumorNormalCounts)
const shares = await vcf.shareBars({ within: "pass" });
shares.total; // { count, filter } carried by shares.sample within "pass" (same population as effectBars)
```

Each of the four kinds runs in its own slot, so calls for different kinds run together while a newer call of the same kind (or a new `ask`) replaces an open one with `replaced`. `effectBars` (and any call whose `within` needs lookups) returns `{ toLookUp, soFar }` until replies arrive: send them with `nextLookup` and call again whenever `Progress.countsToLookUp` changes.

## When the service is busy

A variant is refused only if the service says something about that variant. If the service is busy, broken or out of reach, the variants of that batch stay in the queue. `Progress.held` says how many wait, why, and when the package tries again. It waits about twice as long each time, up to a minute, and never comes back sooner than `Retry-After` asks. The page only has to call `nextLookup` again when `onProgress` is called, or `tryNow` first if the person doesn't want to wait.

Until `Progress.decided` is true, a count is the count so far, and a saved file waits. So nobody is told that there is no match because a lookup is missing.

## Variants that couldn't be judged

A filter answers yes, no or unknown for each variant. It is unknown if a value is missing, the service refuses the variant, or nobody can look it up. `Progress.results` counts only yes, and the list and a saved table hold only those. `Progress.unknown` counts the unknown ones, also those beside a match in the same row, and `Progress.summary.alleles_unknown_reasons` says why. Show that number beside the results, so that nobody takes them for ruled out.

With `keepUnknown` the unknown ones are listed too. `Progress.listed` counts all that are listed, and the column `matched` says which is which. A saved VCF keeps the whole row either way.

## Save the results

`save("tsv")`, `save("xlsx")` and `save("vcf")` write what the command writes for the same question, whatever columns the page shows. `save("xlsx", { columns })` or `save("tsv", { columns })` writes the chosen columns, and a cell without an answer says `refused` or `not looked up` unless a chosen column gives the status.

Excel holds 1,048,575 data rows plus the column headings. The reader counts the selected alleles, any hidden notes you include and the transcript lines it already knows. If they exceed the limit, no bytes are delivered. A later lookup can add lines after writing begins. Write to a destination that discards partial data when the stream fails. On an `xlsx` error the notes remain unsaved. Use TSV for a larger table.

Keep the stream that `const stream = vcf.save("vcf")` gives you. After the last byte, wait for the destination to finish writing and close successfully. Only then call `await stream.confirm()`. It returns `{ myNotes, notes }`, the updated counts and the list from `myNotes()`. If the write fails or the download cannot be verified, call `await stream.abort()`, even if the stream has already ended. Starting a download alone does not prove it reached disk.

When you know the destination, pass its number to `confirm`. Use `await stream.confirm(0)` for the opened file. Assign each other destination a number from 1 to 4294967295 that stays the same while the file is open. Saving again to that number replaces the entire file, even if the new file leaves out rows or the note column. Saving to another number keeps the earlier file. If you cannot tell whether two destinations are the same, use `await stream.confirm()`. The reader will count only that file until the next save, which could overwrite it.

Calling `confirm()` before the stream has delivered its last bytes and closed rejects with `VcfError` code `replaced`. You can keep reading and try again after the destination closes successfully. Cancelling a read or calling `abort()` discards the save permanently, even if the worker has already prepared the whole file. A new question or save replaces the previous unconfirmed save. A late or repeated confirmation also fails with `replaced`. Cancelling or aborting never stops a newer save.

The reply to every lookup holds all that a saved file needs, so nothing that has an answer is looked up again unless the reply is gone, as described below, or a new column is the first to need gnomAD. **A refused variant is asked about twice.** Each goes out with the file's genome build, as in `chr17|7577538|C|T|GRCh38`. If the service refuses it, it goes out once more without the build, because only then does the service say whether its bases fit the other build. A filter that reads only the file has looked up no more than the pages that were shown, and then a saved file needs the other results too. `toSave` says how many before it starts. The page sends them with `nextLookup` while it reads the stream, and cancels the stream to stop. A long file needs its lookups a part at a time, and `onProgress` is called whenever it needs more. The stream waits for the replies, so it never leaves a cell empty because one is missing.

## A person's own notes

```js
const { entries: [first] } = await vcf.page(0, 25);
await vcf.setNote(first.row, first.alt, "Ask the lab again");
```

Each variant can have one note. It stands in `Entry.note`, and `page(0, 25, { noted: true })` lists only the variants that have one. A note never leaves the browser, and the package keeps nothing after the file is closed. **The saved file is what lasts.** `Progress.myNotes.variants` counts current notes. `Progress.myNotes.unsaved` counts changes including removals, so ask before somebody leaves with any. `toSave` says how many notes are on variants that the filter hides, and `save(format, { withHiddenNotes: true })` saves those rows too. They say that they don't match, and those that the file's own values rule out aren't looked up.

`Entry.saved` and `myNotes()` compare the current text with the newest confirmed text for that allele among the files that remain, starting with the file you opened. An edit made during a save still counts if it differs from what went into the file. Undoing it clears the difference. A pending removal appears in `myNotes()` with empty text and `saved: false`. It disappears once a confirmed file includes that allele without the note. A VCF includes every allele on a written row. A table counts only its written alleles and only with the note column. If an overwrite leaves no file covering the allele, the reader marks the change unsaved. Omitting the row cannot confirm a removal.

While the file is read, for the first time or for another person's values, a note waits until the reading has come to its row, and is then written, whatever is asked next. Notes on one row are written in the order of the calls, and no call waits for another row. `myNotes()` waits for the notes given before it. `save` begins once the file is read to its end. So a saved file has the notes of the file itself, and those given until then. `Progress.myNotes` counts a note only once its `setNote` has resolved, so until then ask before somebody leaves. If `setNote` rejects, the package doesn't have the note, and only the page still does.

- **In a VCF** a note is in the INFO field `HGVS_my_note`, one for each alternate allele, percent-encoded as our other fields are. Opened again, the file shows its notes. A row whose notes didn't change keeps its field byte for byte. Other programs may drop the line that describes it from the header, or write their own: the notes still show, and the next saved file describes them again. Only if the header says that a field of that name isn't text, such as a number of another program, is ours `HGVS_my_note_2`. The command keeps the field too.
- **In a table** your note goes in `hgvs_my_note`. In a full table with lookups, the service’s sentences follow in the last column, `warnings`. The command writes it as well when the header of the VCF names the field. If only the rows have it, the command says how many notes its table lacks and how to see them. A tab or a line break becomes a space, so a note with one still counts as unsaved until a VCF holds it. A table saved after that VCF doesn't change that. A note that starts with `=`, `+`, `-`, `@` or a quote gets a `'` in front, so that a spreadsheet can't run it. The same goes for every text from the file, such as its IDs.

If the file is moved or changed while it is open, nothing can be saved from it any more. `myNotes()` still has every note with its variant, so offer those.

## What leaves the browser

Nothing, unless the page sends it. The package makes no request but for its own files. The WebAssembly module has no imports, so it can't reach anything at all, and the build fails if it ever gets one.

The only text meant for a service is the body of a batch. It holds the alleles to look up, the genome build, the wanted transcripts and the wanted fields, and never a sample's name, a genotype, an ID, a note or a line of the file. Only the alleles that the shown page, the filter, the sort or a saved file need are in it. Without a filter, that is the shown page.

The package stores nothing. `close()` stops its worker, and the browser frees all of its memory. Call it at any moment: a lookup that is still open ends quietly, and the next file can be opened at once.

## Where it differs from the command

- **A line that can't be read** is counted and listed, and the rest of the file opens. The command stops there, because a script must not go on with half a file.
- **Without a filter that looks something up,** the summary counts no lookups. The command counts those for its output too.
- **A page takes GRCh37 from the file's header.** The command looks a file up on GRCh38 unless `--assembly` or the setting says GRCh37, and refuses a file whose header names another build than that.
- **How common a variant is** (`rare`, `gnomad` and the fields that start with it) is asked for only when the filter, the sort or a column names it. A service can lack it for a build. Then those variants wait, and `Progress.held` gives the reason. An empty number doesn't say that the variant is rare. `Progress.summary.gnomad_cannot_say` counts the variants that the filter leaves out because gnomAD can't say how common they are, with the reasons and with the `filter` that finds them. Offer that filter, so that nobody loses a candidate without a word.
- **A file on the other build** shows itself while its variants are looked up. `Progress.summary.other_assembly` counts the rows that don't fit the build asked for but fit the other one. `likely` says that the whole file seems to be on that one. Show its `note`, and offer to open the file again with `assembly` and `overHeader: true`. `Progress.summary.wrong_bases` is there in its place when the other build doesn't explain the misfits. Then show its `note` without that offer. The command fails with exit code 1 when at least three rows don't fit and they are a quarter or more of those compared, whichever of the two it is. A VCF saved after that has a line in its header, `##HGVS_read_as`, that the package and the command read.
- **A page needs no build** if nothing is looked up. Otherwise a file whose header names none is refused with the code `assembly_needed`, and the page can ask the person.

Everything else is the same: the filter language and its messages, which rows match, the counts and notes, the order, and the bytes of a saved table or VCF. The tests hold the package to that with the command as the judge.

## Size, time and memory

A page loads about 440 KB with Brotli, or 590 KB with gzip. Load it early, and the person won't wait for it.

| | 90,699 variants (as many as an exome) | 4,096,123 variants (a genome) |
|---|---|---|
| First 25 matches | 0.03 s | 0.03 s |
| Whole file read | 0.2 to 0.3 s | 8 to 11 s |
| New filter, first 25 matches | 0.01 s | 0.01 s |
| New filter, all matches | 0.02 s | 0.8 to 1 s |
| Memory, Chromium | 50 MiB | 175 MiB |
| Memory, WebKit | 100 MiB | 400 MiB |

These are for a block gzip file on an Apple M5 Max, with a filter that needs no lookups. The memory is what the page takes beyond an empty one, at its highest. With Chromium slowed about four times, as on a phone, the smaller file shows its first 25 matches in 0.25 s and those of a new filter in 0.05 s. No real phone has been measured.

With a family the values of all three people are kept, so reading takes longer: 0.25 s for 90,000 rows and 2.8 s for a million, where one person takes 0.12 s and 1.3 s. That is 10 MiB more for the million. After that each question about them takes 0.04 s in the smaller file, and `counts` with four questions 0.15 s.

The rest depends on the question. Replies take up to 64 MiB, and past that the oldest go. That never changes a match, a count of results or the order. A row or a saved file that needs a reply that is gone waits and has it looked up again, and the choices for a column come without counts.

A sort by something that was looked up keeps its value for each result. By gene, that was 12 MiB for 100,000 results and 43 MiB for 400,000 when ten neighbours in a row have the same gene, and 24 and 98 MiB when no two do. For all of a genome that would be about 0.4 to 1 GiB. That is an estimate, and there is no limit, so filter a genome before you sort it by gene.

## Build it

```sh
python3 release/build_web.py OUT_DIR
```

It prints the SHA-256 of each file. The same commit gives the same bytes in any folder of one system, so you can pin a version and check it. A Mac and a Linux machine gave modules that differ by some bytes, and we don't know why yet. So check a pinned module on the kind of machine that built it.

## Content security policy

The page needs `script-src` and `worker-src` for the two scripts. The policy that comes with `hgvs-vcf-worker.js` needs `'wasm-unsafe-eval'` in `script-src` and your own origin in `connect-src`.
