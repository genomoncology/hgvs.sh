# Shared file cases

Each folder holds one VCF file, any PED file and lookup replies it uses, and a `cases.json` file with questions and hand-worked answers. No file names a command, a function or a button.

The VCFs, PED files and lookup replies here are invented by hand for offline checks, not recorded from a real service. Every answer in `cases.json` carries a `how` line that says how it was worked out by hand.

## Shape of `cases.json`

- `file`: VCF filename in this folder.
- `ped`, `roles`, `sample`, `assembly`, `transcripts`: optional defaults for opening the file (`ped` is a filename in this folder; a case may override any of them, and `ped: null` clears the folder's default PED).
- `replies`: optional filename of a JSON map of `CHROM|POS|REF|ALT` to invented lookup replies. A folder without `replies` can't be run offline for `effects` or any `within` filter that looks up variants.
- `cases`: list of questions, each with `name`, `how`, `kind` (`family`, `tumor_normal`, `shares` or `effects` — domain names, not one package's), optional `within` filter, optional `who` (`child` or `tumor`, for `shares`/`effects` when a file has both), and either `expected` final answer or `expectedError` (`code` and `why`) when the call must be refused.

Each nonempty filter lists the exact alleles counted beside it. With `two_hits`, only `whole` and `total` keep their filters because another condition would retest both partners.

## Other file questions

`questions.json` uses the same folders. Each `menus` case checks all local fields against the filter for each value and for missing, with the listed errors for fields needing a sample or family. Use the `charts` folders for both `within` questions and check each part against its filter. The `people` questions run in order on one open file. Filter answers are pairs of one-based data row and alternate allele in file order. The `errors` questions use the single sample offline. Save the note and reopen it. The table cases use the recorded table replies and compare the added cells up to the date-dependent release column.

The four variants tables are made by hand. The Excel file uses the test workbook with its sheet data replaced. The recorded service replies are in `crates/hgvs-cli/tests/check_table/replies.json`.

`states.vcf` and `states.json` are invented, including the positions, gene and transcript. The first is an unseen variant with no quality measurement. The second has zero quality, no filter result and unknown frequency. The third was refused. For `warnings`, the first has a splice distance, the second has an empty string after a successful lookup, and the third has null with state `refused`.

For each `ordered` question, use the selected sample and all five roles. Read every column of every row in the given order, then repeat with `again` and return to the original sample. The numbers are worked out from GT, DP, GQ and AD. The `frame` and `refusals` answers are column vectors. Nulls have a companion column ending in `_state`. The invented names in `refusals.json` use the shape of `../annotate/protein-refused.json`. Ask once with and once without the listed cause columns.

Use `service.json` for the local service. The table routes pair exact requests with the corresponding records from the table recording above, restricted to the two names asked for. The VCF route takes batches of coordinates from the case's reply map. Remove the optional assembly suffix for the map key, echo the full input, preserve request order, and include the optional data and release only for fields requesting it. Use the case's transcripts or requestTranscripts when given. For the outage, return the indicated HTTP error for the second coordinate until retry. All service versions on this route are invented.

Use the single sample offline for `invalid`. For `broken` and `interrupt`, keep the header and repeat the first record as specified. For the broken file append the bad line and the last record. The indexed reader skips the bad line. A stream stops there. For `failedSave` save the noted file inside a nonexistent directory, then retry in an existing one. Compare the original table columns and each added cell by heading, treating a JSON null as a blank. Only the date after the release prefix varies.

The `menuAnswers` cases give a check independent of filtering for every field in `fields`. Compare the exact counts by label or the two ends of a numeric range. A field absent from the missing-count map has zero gaps counted as missing. A refused request in `states.json` makes the answer unavailable for one allele. It adds nothing to the missing count.

For the invented family in `pc.vcf`, `pc.json` holds the demo's GRCh38 `POST /annotate` results keyed by input, with canonical transcripts and fields `names`, `clinvar` and `gnomad`. Both changes reach PC even though the first lists LRFN4 first.

`two_hits.tsv` is a hand-written family exercise, including the expected answers. Use GRCh38, REF A, GT with optional child PS and the filter `pass and two_hits`. The last two columns give partner positions and ALTs for each sex. Commas separate partners and a semicolon separates the answers for successive ALTs. `?` means unknown, `out` fails the earlier filter and a dot stands for a missing gene.

`two_hits.vcf` and `two_hits.json` are the first pair from that exercise and its invented service replies. Each allele names the other row and change.

`family-hits.vcf` takes five rows from the same exercise. Its hand-written replies are in `two_hits.json` and its answers are under `twoHits` in `questions.json`. Count alleles, so one pair gives two matches. All five pass, none has a quality reading and the last has no gene in the reply. Before asking for `two_hits`, the family counts and choices explain the need for gene names without sending anything.

`frequency.vcf` and `frequency.json` are invented by hand. Read both columns of the `frequency` question as for `frame`. Each reply gives just the group counts for the comparison.

The `caller-*.vcf` files are hand-written excerpts in each caller's format. Their `menuAnswers` give the positions and alternate alleles for each answer as well as the menu counts. A missing flag leaves its table cell empty.
