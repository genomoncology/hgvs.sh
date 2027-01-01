# Client examples

`https://hgvs.sh` isn't live yet, so set `HGVS_URL` to the address of a service you can use when running `check_service.py` or live requests.

The [first lookup request](first-lookup/request.json) goes to `POST /annotate` once. The [response](first-lookup/response.json) is the complete expected JSON for HTTP 200 and for the single line on standard output from the installed command. Compare JSON objects independently of key order. Each example holds only fields the client knows, so an extra field or another request fails the example. Inside `names[].protein`, `prediction` is required (`known`, `unknown`, `absent`, or `refused`); `hgvs_p` is required for `known` and `unknown` when requested and omitted for `absent` and `refused`, and `error` is required for `refused` and omitted otherwise.

The identifiers, record and release names are invented for offline tests. The client test helper can return this static response without parsing the variant or loading indexes. Use this command only with that loopback helper.

```sh
hgvs --url "${TEST_URL:?Set TEST_URL to the loopback test server}" --json annotate 'NM_999999999.1:c.4G>A' --assembly GRCh38 --transcripts canonical --fields names,clinvar
```

## Variant addresses

The search, notes, elsewhere, listed, gene and guide examples keep their recorded annotations and release information. We updated the address fields separately from live replies for the same input or genomic name on the same build, matching the genomic change. The service can return a path for X and a second path for Y. Earlier services can omit both. The invented first lookup still has neither.

## Shared reply rules

Without an explicit transcript list, the version that was typed can stand first, followed by the canonical ones. Use the `canonical` flag to identify them. With a list, the service returns each requested accession once in request order. Unplaced and non-overlapping rows keep `catalog`, `strand`, `label` and `mane_ensembl` when requested and available.

- `POST /transcripts` returns the annotation shape with every names field except `protein`, `consequence` and `so_terms`, and without `clinvar`.
- `POST /map/c-to-p` returns `location` and a nested `protein` with prediction `known`, `unknown` or `absent`. Only annotation can return `refused` inside `protein`.
- `POST /parse` takes only `variant` or `variants` and returns the expanded spelling in `hgvs`.
- A batch says `assembly` and `releases` once at the top, then `results`. `canonical_set` goes beside them for `annotate`, `transcripts`, and `g-to-c`. `normalize` and `validate` carry `assembly` without `releases`. `parse` uses no data and carries neither.
- Every batch row holds its fields directly with `status` and `input`. An error row holds `status: "error"`, `input`, and `error`.
- `label` uses fixed values in priority order: `mane_select` (MANE Select), `mane_plus_clinical` (MANE Plus Clinical), `refseq_select` (NCBI's RefSeq Select, for a transcript that MANE doesn't name), and `listed` (on the list that the operator of a private service supplied). Readers keep any other text as-is.
- `hgvs_c` holds both `c.` (coding) and `n.` (noncoding) transcript names. `hgvs_g` holds both `g.` genomic names and `m.` mitochondrial names.

## How `transcripts` reports defaults

| What happened | What the reply says |
|---|---|
| Chosen from MANE | `canonical_set` is `mane`, `canonical` is true, and `label` says which MANE list |
| Chosen from an operator's own list | `canonical_set` is `private` and `canonical` is true. `label` still says what the transcript is, so a listed transcript that is also MANE Select says `mane_select`, and any other says `listed` |
| The gene has no default | The gene is in `genes_without_canonical` |
| This service chooses no defaults | `canonical_set` is missing |
| Nothing overlaps | `names` is empty and `names_available` is 0 |

No transcript is ever chosen because it came first.

## What a search answers

`POST /search` takes `variant` or `variants`, and `assembly`. It answers in one of four kinds. The fields present say which one it is:

- `number` and `variants` give every change listed under one number, with its own `variant_id`. A change can have a `clinvar_name` without a genomic place on this build. The optional `only_on` names the other build. The optional `combinations` lists record IDs for combinations that share the number. Their classifications do not belong to the individual changes.
- `changes`: every DNA change that gives a protein change, with `gene`. `fits_canonical` is false when the name fits only on another transcript, and `canonical_has` then says what the default one has there. `older_count` lists names that a paper with an older count may mean, each with ClinVar's records of it. `also_listed` holds other variants that ClinVar lists under the name, each with the exact name to send and its ClinVar records. A change without a single place on the genome has an `error` in place of `hgvs_g` and `clinvar`.
- `readings`: an `X` can mean a stop or any change. Each reading says what it `means`, and has its own `variant`, `gene` and `changes`, and `also_listed` if ClinVar lists that meaning for another variant. One reading alone, which means `another_count`, is a name whose number isn't today's: `variant` is today's name, `left_out` how many amino acids the older count leaves out, and `clinvar_lists` the name as ClinVar lists it.
- `read_as`: one variant, with the fields of an annotation. `read_as` says which name and build it was read on, whether that is the default transcript, what else in the text agrees, and what wasn't compared. Its `old_name` is the text as ClinVar lists it, if it's an older name of this variant, and `by_todays_numbers` is what it would mean today. Its `said` holds sentences for people about this reading. A client that shows text prints those, each once, in place of its own. Its `also_listed` holds other variants with that name. If the text states no transcript, `other_places` has the `count` of other places in ClinVar where the DNA change fits another transcript of the gene, and the `first` of them. 0 means that the service compared and found none. Without the field it didn't compare.

For a protein name, the service can also send `answer` beside `changes` or `readings`. Its `address` matches the change that stands out and `because` says why. The list stays complete. Older services omit this field.

On December 27, 2026 we recorded PTEN K183* and MECP2 Arg306Cys on both builds and refreshed only `answer` in the earlier searches here and in the guides, matching each address to a recorded change. The other fields keep their original recordings.

A refusal can name the other genome build in `details`: `matching_assembly`, and `matching_name` with the name to send there. Either the written bases fit there, perhaps by chance, or only that build has the bases of the transcript.

A client never fails on another kind. It keeps the fields that it doesn't know and shows them. Beside a kind it does know, it passes on a new field [as in every other reply](#replies-from-a-newer-service).

## One-call annotation

### Keys that are always sent vs. on-demand

Asking for an always-sent key by its own path is allowed. Every other key listed here appears only when asked for, and is refused if present unasked.

| Location | Always sent | Appears only when asked for |
|---|---|---|
| Top-level / batch envelope | `assembly`, `releases`, per-row `status`, `input`, and `hgvs_g` (on `ok` rows) | `names`, `names_available`, `canonical_set` (when the assembly has one), and `genes_without_canonical` (when any) come with any `names` path; `same_number_on_other_build` comes when the variant is a position without its genome build and fits the other build too, whatever is asked for; `clinvar` comes with any `clinvar` path and `gnomad` with any `gnomad` path. `clinvar` alone brings neither `names_available` nor `canonical_set`; `summary`, `nothing_found` and `not_held` come with `summary`, and `releases` then names every source of the build. One variant without `fields` has them beside `names` and `clinvar`, unless it asks for all transcripts. An older service leaves them out there |
| `summary[]`, `nothing_found[]` | `about`, `finding` | `warnings`, `more`, `source`, `status` (on the line about `frequency`), `open`, `other_genes` and `other_build`, each only where there is something to say |
| `names[]` row | `transcript`, `gene`, `canonical`, either `hgvs_c` or `error`, `note` (when there is something to know about the name), and `chosen_version` (when `canonical: true` and NCBI chose another version of the same accession) | `catalog`, `strand`, `label`, `mane_ensembl`, `protein`, `consequence`, `so_terms`, `location` |
| `names[].protein` | `prediction`, `error` (required when `prediction` is `refused`, omitted otherwise; comes with `names.protein` or any path under it and is not a path of its own) | `hgvs_p` (omitted when `prediction` is `absent` or `refused`, or unasked) |
| `names[].location` | — | `region`, `number`, `total` |
| `clinvar.records[]` | `variant_id` | `classifications`; `conditions` and `submissions`, each only by its own name |
| `clinvar.records[].classifications[]` | `kind`, `text` (`string` or `null`) | `review_status`; `statements` for a `somatic_clinical_impact` entry, only with `clinvar.records.classifications` or a parent |
| `clinvar.records[].classifications[].statements[]` | `text` (`string` or `null`), `submissions` | `assertion_type`, `clinical_significance` |
| `clinvar.records[].conditions[]` | `accession`, `kinds`, `names` | — |
| `gnomad` | `status` | `reason` (only with `not_covered`, and always then); `allele_count`, `allele_number`, `highest` (`null` when gnomAD names no group), `groups` and `warnings` (only with `seen` and `zero`, and always then); `frequency`, `homozygotes` and `hemizygotes` (only with those two, and not always) |
| `gnomad.highest`, `gnomad.groups[]` | `group`, `allele_count`, `allele_number`, `frequency` and `homozygotes` (`null` when gnomAD gives none), `hemizygotes` (only on X and Y outside their shared ends) | — |
| `clinvar.records[].submissions[]` | `submitter` (`string` or `null`), `classifications` (each with its `review_status`, `assertion_type` and `clinical_significance` when ClinVar gives them), `origins`, `conditions` (`null` when unknown) | — |

`consequence` and `so_terms` mean the same as in a `c-to-p` reply. A service may leave out either one even when asked. A row with an `error` in place of `hgvs_c` has neither. An empty `so_terms` list means the consequence has no matching term, so JSON and the packages' typed replies keep it apart from a missing list. Tables, and an annotated VCF with one transcript, show both as empty, so check `consequence` there.

A line of `summary` says one thing about the variant. `open` is what to ask for the rest: `fields`, and perhaps `transcripts`, for the same variant, or the `address` of a gene or of another variant. A client opens it with one call. `about` is a word that can be new, so a client passes it on, as it does with a new `status` or a field in `open` that it doesn't know. `not_held` names what the service doesn't have, and stands beside `releases`. [summary/replies.json](summary/replies.json) has what a real service says about seven variants, each beside the lines of its own page. `more` in a line is a text of its own, so the packages, which keep new fields in `more`, call it `rest`. The `not_held` list in [guides.json](guides.json), [annotate/summary.json](annotate/summary.json), [summary/replies.json](summary/replies.json) and [additions/beside.json](additions/beside.json) was taken again on December 30, 2026.

Beside `"status": "no_match"`, `clinvar` can say where ClinVar has the change instead. `only_together` holds the change's own `variant_id`, which has no classification, and `combinations`, each with its `variant_id` and the other changes in `with`. `as_haplotype` holds the `variant_id`, the `name` and, if there is one, `classified_for`. No recorded reply has either beside `records`. If a service sends them there, a client passes them on in the same types. In `read_as`, `protein_agrees_on` names a transcript on which a protein change agrees if the gene's default one has another there. Others can agree too. [elsewhere/replies.json](elsewhere/replies.json) has what a real service answers to such names. A client must not show such a change as one that ClinVar doesn't have, nor say only that the protein change agrees.

`listed_by_name` can stand beside `status` or beside `records`. It holds each other record that ClinVar lists under a name of the change: its `variant_id`, the `name`, and the `change` that ClinVar gives it. That is another change, unless `place` says why nothing shows it: `none`, `not_exact`, `other_build`, `not_compared` or `no_change`. `bases` can come with `not_exact`. [listed/replies.json](listed/replies.json) has what a real service answers to such names, and what its own page says about them. A client says it before the change's own classification, in the words of that page. A `place` that it doesn't know is no error, and it still names the record.

`same_number_on_other_build` holds the other build's `assembly`, the `hgvs_g` there, `gene` and `hgvs_c` if a default transcript lies there, and all of it as a sentence in `message`. The service goes by the text alone, so it sends this also when the request has an `assembly`. A client leaves it out when a person named the build, and never shows it for the rows of a file. A `note` has a `code` and a `message`. With `other_bases` the genome has other bases there than the transcript. If that leaves no name, the same code and a sentence stand in `error`. [notes/replies.json](notes/replies.json) has what a real service answers to such positions and names, with and without their build. A row of a file goes out with its build, as in `chr17|7577538|C|T|GRCh38`. A refused one is asked about once more without it, because only then does the service say which build its bases fit.

`clinvar.records.conditions` and `clinvar.records.submissions` are the one exception to a parent path selecting everything under it. `clinvar` and `clinvar.records` leave them out, and a reply that has either one without its own name in the request is refused. Neither has a path below it. A submission's `conditions` are the names that ClinVar matched to it, or the submitter's own words when it matched none. ClinVar also matches names to what a submitter saw in its patients, such as “breast cancer” beside a submission for an inherited syndrome. `null` says that the service couldn't tell the two apart, so a client never shows the wrong disease. `annotate/clinvar-evidence-batch.json` has one.

`gnomad.status` keeps four answers apart. `seen` has at least one copy and `zero` has none. `not_seen` says that nobody has the variant, and `not_covered` that gnomAD can't tell. A client must never show the last one as rare. `homozygotes` leaves out people with a single X or Y. `hemizygotes` counts them, and is missing, never 0, where nobody has a single copy.

Clients refuse a row for another input, a typed transcript list whose rows do not match the asked accessions in order (duplicates once), a field nobody asked for, two canonical rows for one gene, an invalid `chosen_version` or `mane_ensembl`, a release missing for a part that is present, or a whole number above `9007199254740991`. The shared [refusals table](annotate/refusals.json) covers every operation — each entry changes one thing from a good fixture to trip one check, and is run by Rust, Python, TypeScript, and R. The reader checks the requested parts before their releases, so an unexpected part fails the field check on its own.

## ClinVar classifications by their terms

Each line of [filter/classifications.tsv](filter/classifications.tsv) has a filter field, a classification and the terms that `has` finds in it. `FIELD has "TERM"` matches the text if the term is on its line, and `not FIELD has "TERM"` if it isn't. `FIELD = "TERM"` matches only the text that is the term itself. All but the last two are the texts in ClinVar's release of May 3, 2026. Nobody has used those two yet.

## The guides' answers

[guides.json](guides.json) holds the replies to the [guides](../docs/guides) recorded on December 28, 2026. The command reference tests use the same replies.

## Replies from a newer service

Clients pass on a key they don't know, at any depth, including in `releases` and inside `error` objects. `--json` shows it in its place, typed results hold it in `more`, and tables leave it out. A key beside `results` goes into each answer as `envelope`, an object of its own, so that it can't take the place of one of the answer's keys. Each entry of the [extra fields table](additions/extra-fields.json) adds one key to a good fixture. The result must hold that key and otherwise equal the result of the fixture.

An unreadable row, an echo for the wrong input or an unfamiliar value in a fixed list fails just that batch position, with the original input and the code `invalid_response`, and the other rows keep their answers. In a single reply it fails the call. A wrong number of results, invalid shared fields or malformed JSON still fails the request. The fixed lists are `status`, `strand`, `region`, `prediction`, `shift`, `edit_kind` and the `code` of a validation issue. Each entry of the [unknown values table](additions/unknown-values.json) gives the `message`, and for a batch the `row` that fails.

Two keys still tell shapes apart. An answer with an `error` beside it is refused, and so is a `clinvar` object with both `records` and `status` or with neither.

[check_service.py](check_service.py) compares each reply of a running service with what the command printed, and fails on any difference. It also fails on a field that `schemas/` doesn't list. The client passes that field on, but has no type for it. And it compares the service's own `/openapi.json` with `schemas/`: a field that the client needs and the service may leave out, or a new word in a fixed list, fails before anyone meets such an answer. Run it with the client and the service that are about to be released:

```sh
python3 conformance/check_service.py "$(command -v hgvs)" "${HGVS_URL:?Set HGVS_URL to the service}"
```

## Service capabilities

The [one-build](info/one-build.json), [two-equal-builds](info/two-equal-builds.json) and [two-builds](info/two-builds.json) examples use invented values to show the HTTP 200 response shape of `GET /info`. `assemblies` is a non-empty list of per-build objects in service order with the default build first; each build carries its own capabilities, fields, releases, transcript `catalogs` and ranking support. In [two-builds](info/two-builds.json), GRCh38 advertises both providers and ranking while GRCh37 advertises one without ranking.

`limits` may carry `max_transcripts`, a whole number above zero. It is the longest `transcripts` list in one request, as in [max-transcripts](info/max-transcripts.json).

Build names must be unique and non-empty. Inside each build, the listed providers must match `releases` one-to-one, every field must name a listed provider for that build, `transcript_ranking: true` requires a non-empty `catalogs`, and all labels must be printable single-line strings. Clients reject replies in the old flat shape, repeated build names, an empty `assemblies` list or a field whose provider is missing from its build.

## Classification spellings

The copies in `annotate/`, `elsewhere/`, `gene/`, `listed/`, `notes/`, `search/` and `summary/` used for exact output comparisons have one manual change to the recordings. We wrote `somatic_clinical_impact` for the classification kind in place of `somatic` (including condition kinds and gene counts) and for the `clinical_impact` key in a gene’s `by_classification`. Origins still say `somatic`. The guides replay the earlier service spelling.

## Example sources

Real examples are responses recorded from a service on GRCh38 on December 23–24, 2026 (names 2026-12-23, ClinVar 2026_May, with gnomAD 4.1 exomes in the multi-reply files, [guides.json](guides.json) and [annotate/protein-refused.json](annotate/protein-refused.json)), with every field of the request. The data release dates stand in `releases`, and any live request IDs are replaced with an invented placeholder (`req-example` or `req-mixed-2`). These files are used by the offline test suites; to check a running service against the client, run [check_service.py](check_service.py). Two things are omitted from the recordings: fields that this client does not know by name, and what the table below marks as shortened (including `note` beside an answer in `search`, `filed_as` in `elsewhere`, and `earlier_names`, `other_names` and `gene_name` in `gene`). ClinVar 13961 has a germline, a somatic clinical impact and an oncogenicity entry, and every example that asks for its classifications shows all three. Rule numbers refer to [how names are decided](../docs/decisions/how-are-names-decided-when-tools-disagree.md). For a mixed batch, “Real” describes the successful row, which follows the same rule as the single example. The error rows illustrate the [batch rules](#shared-reply-rules) with invented errors, except in `annotate/mixed-batch.json`.

| File | Example | Source and rule |
|---|---|---|
| [additions/beside.json](additions/beside.json) | Real | The answers of December 28 and 29, 2026, to 75 questions that get a note, a warning or a flag beside the answer, as they came. `described` has the service's own words about each field of every reply, so a new one is noticed. |
| [additions/extra-fields.json](additions/extra-fields.json) | Invented | One added field in a valid reply, for every operation and `/info`. |
| [additions/other-places.json](additions/other-places.json) | Real | The answers of December 28, 2026, to three names: one that fits two other places on other transcripts of its gene, one that fits none, and one that states its transcript, so that the service didn't compare. |
| [additions/read-as.json](additions/read-as.json) | Changed by hand | The recorded answer to `BRCA2 6174delT`, with `said` added in `read_as`. No service sends that field yet. |
| [additions/unknown-values.json](additions/unknown-values.json) | Invented | One unfamiliar value in a valid reply. |
| [annotate/all-transcripts.json](annotate/all-transcripts.json) | Real | Rule 1, RefSeq *BRCA2* NM_000059.4 (MANE Select, ENST00000380152.8) and NM_000059.3, exon 11 of 27, ClinVar 9325. The default comes first. |
| [annotate/chosen-version.json](annotate/chosen-version.json) | Invented | Missing default version for `chosen_version`. The names follow rule 1, RefSeq *BRCA2* and ClinVar 9325. |
| [annotate/clinvar-conditions.json](annotate/clinvar-conditions.json) | Real | ClinVar 140821, *TP53* c.844C>G, with only its five conditions. From ClinVar's public `variant_summary_2026-05`. |
| [annotate/clinvar-evidence.json](annotate/clinvar-evidence.json) | Real | ClinVar 4530241, *TERT* c.-124C>A, a record with only somatic clinical impact with three conditions and three submissions. From ClinVar's public `variant_summary_2026-05` and `submission_summary_2026-05`. |
| [annotate/clinvar-evidence-batch.json](annotate/clinvar-evidence-batch.json) | Invented | A real record with one submission, then an invented one with empty lists, a condition with two names, a submission without a submitter and one whose conditions are unknown, then a variant without a record. |
| [annotate/clinvar-evidence-long.json](annotate/clinvar-evidence-long.json) | Real | ClinVar 12364, *TP53* c.844C>T, with all 22 conditions and 49 submissions (OMIM's entry omitted), in germline, somatic clinical impact and oncogenicity. From the record's XML in ClinVar's public `ClinVarVCVRelease_2026-05`. |
| [annotate/clinvar-submissions.json](annotate/clinvar-submissions.json) | Real | ClinVar 1120563, *SAMD11* c.1929G>T, with only its one submission. From ClinVar's public `submission_summary_2026-05`. |
| [annotate/clinvar-only.json](annotate/clinvar-only.json) | Real | Rule 1, ClinVar 13961 without names. |
| [annotate/consequence.json](annotate/consequence.json) | Invented | The no-canonical example below with a `consequence` and `so_terms` added to its two coding rows and its noncoding row. |
| [annotate/consequence-batch.json](annotate/consequence-batch.json) | Invented | A coding, a splice and a start codon row in *BRAF*, with the `consequence` and `so_terms` of the `c-to-p` examples. The start codon has an empty list. |
| [annotate/deep-path.json](annotate/deep-path.json) | Real | Rule 1, RefSeq *BRAF* and ClinVar 13961 with only gene and classification kind requested. The service adds each entry's text and leaves out `review_status`. |
| [annotate/gnomad.json](annotate/gnomad.json) | Real | *CFTR* F508del in gnomAD's exomes, release 4.1, with every group. From gnomAD's public files. |
| [annotate/gnomad-batch.json](annotate/gnomad-batch.json) | Real | One variant for each other answer: *CFTR* c.1523G>A listed without a copy (`zero`), *TP53* g.7669497T>G that nobody has (`not_seen`), its neighbor g.7669496C>T that too few people were read for (`not_covered`), and one on X with 206 people who have a single copy. From gnomAD's public files. `hemizygotes` is gnomAD's count for XY where it marks the place as outside the shared ends. |
| [annotate/mane-partner.json](annotate/mane-partner.json) | Real | Rule 1, MANE Select *BRAF* partner ENST00000646891.2 requested alone. |
| [annotate/mane-plus-clinical.json](annotate/mane-plus-clinical.json) | Real | Rule 1, RefSeq *BRAF* with `transcripts: ["NM_001374258.1"]`, MANE Plus Clinical ENST00000644969.2, exon 16 of 20, ClinVar 13961. One requested transcript out of 17. |
| [annotate/mixed-batch.json](annotate/mixed-batch.json) | Real | Rule 1, RefSeq *BRAF* and ClinVar 13961. Both rows are real. Only the request ID is invented, because the service makes a new one each time. |
| [annotate/names-only.json](annotate/names-only.json) | Real | Rule 1, RefSeq *BRAF* and MANE Select without ClinVar. |
| [annotate/no-canonical.json](annotate/no-canonical.json) | Real | Rule 1, RefSeq *GOLGA8S* NM_001355465.1, NM_001355465.2 and NR_038843.1. No MANE default or ClinVar match. |
| [annotate/no-clinvar-match.json](annotate/no-clinvar-match.json) | Real | Rule 4, RefSeq NM_004333.6 and [HGVS](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/): a splice site gives `p.?`. No ClinVar match. |
| [annotate/non-overlapping-list.json](annotate/non-overlapping-list.json) | Real | Rule 1, RefSeq NR_121638.1 and NM_004333.6 in request order. The non-overlapping *BRAF* row keeps its MANE Select label and partner ENST00000646891.2. |
| [annotate/one-gene.json](annotate/one-gene.json) | Real | Rule 1, RefSeq *BRAF* V600E, MANE Select ENST00000646891.2 and ClinVar 13961. |
| [annotate/protein-refused.json](annotate/protein-refused.json) | Real | Rule 1, RefSeq *ABO* NM_020469.2. GRCh38 lacks one base of the transcript beside this place, as in blood group O, so the service names the change on the transcript and refuses its protein. |
| [annotate/refusals.json](annotate/refusals.json) | Invented | Single changes to valid replies exercise the shared reader rules, including default-first order without a transcript list. |
| [annotate/summary.json](annotate/summary.json) | Real | *BRAF* V600E with `summary` alone, December 28, 2026. |
| [annotate/tumor-tiers.json](annotate/tumor-tiers.json) | Real | What ClinVar's tumor tiers are about, May 2026: *KRAS* G12D, *BRAF* V600E, *WT1* c.1400G>T, *EGFR* L858R, *ABL1* V299L, *DICER1* c.5127T>A and *APC* Y935*. Shortened: classifications for inherited disease are left out. |
| [annotate/two-genes.json](annotate/two-genes.json) | Invented | Two defaults in different genes exercise the single-default helper. |
| [annotate/unplaced-row.json](annotate/unplaced-row.json) | Invented | A placement error beside a successful transcript tests per-row errors. |
| [first-lookup/request.json](first-lookup/request.json) | Invented | Loopback request for an offline command test. |
| [first-lookup/response.json](first-lookup/response.json) | Invented | Loopback reply with invented identifiers, record and releases. |
| [info/max-transcripts.json](info/max-transcripts.json) | Invented | The one-build example with a limit on transcripts. |
| [info/one-build.json](info/one-build.json) | Invented | GET /info shape with one assembly. |
| [info/two-builds.json](info/two-builds.json) | Invented | GET /info shape with different capabilities per assembly. |
| [info/two-equal-builds.json](info/two-equal-builds.json) | Invented | GET /info shape with matching capabilities. |
| [map/protein.json](map/protein.json) | Real | Rule 1, HGVS and RefSeq NM_004333.6, Val600Glu in exon 15. |
| [map/protein-absent.json](map/protein-absent.json) | Real | Rule 4, RefSeq NM_004333.6. A place inside an intron has no protein prediction. |
| [map/protein-batch.json](map/protein-batch.json) | Real | Rule 1, RefSeq NM_004333.6 Val600Glu and a reference mismatch. |
| [map/protein-splice-site.json](map/protein-splice-site.json) | Real | Rule 4, RefSeq NM_004333.6 and [HGVS](https://hgvs-nomenclature.org/stable/recommendations/RNA/splicing/): a splice site gives `p.?`. |
| [map/protein-unknown.json](map/protein-unknown.json) | Real | Rule 4, RefSeq NM_004333.6 and [HGVS](https://hgvs-nomenclature.org/stable/recommendations/protein/substitution/): a changed start codon is `p.(Met1?)`, and its effect is unknown. |
| [map/to-genome.json](map/to-genome.json) | Real | Rule 1, RefSeq NM_004333.6:c.1799T>A on NC_000007.14. |
| [map/to-genome-batch.json](map/to-genome-batch.json) | Real | Rule 1, RefSeq NM_004333.6 and an unknown accession. |
| [map/to-transcript.json](map/to-transcript.json) | Real | Rule 1, RefSeq *BRAF* NM_004333.6 and MANE Select ENST00000646891.2. |
| [map/to-transcript-batch.json](map/to-transcript-batch.json) | Real | Rule 1, RefSeq *BRAF* NM_004333.6 and a reference mismatch. |
| [map/to-transcript-noncoding.json](map/to-transcript-noncoding.json) | Real | Rule 1, RefSeq *GOLGA8S* NR_038843.1:n.1646T>C in `hgvs_c`. |
| [normalize/mitochondrial.json](normalize/mitochondrial.json) | Real | Rule 1, MITOMAP m.3243A>G and ClinVar 9589 on rCRS NC_012920.1. |
| [normalize/mixed-batch.json](normalize/mixed-batch.json) | Real | Rule 1, HGVS 3′ rule on NC_000001.11 and a reference mismatch. |
| [normalize/shift-3prime.json](normalize/shift-3prime.json) | Real | Rule 1, HGVS 3′ rule shifts the deletion on NC_000001.11 from 12722688 to 12722695. |
| [parse/genomic.json](parse/genomic.json) | Real | Rule 1, HGVS genomic syntax. Parsing accepts a mismatched reference base. |
| [parse/mixed-batch.json](parse/mixed-batch.json) | Real | Rule 1, HGVS genomic syntax and an incomplete substitution. |
| [parse/protein.json](parse/protein.json) | Real | Rule 1, HGVS protein syntax with the site in the edit and the expanded spelling. |
| [search/replies.json](search/replies.json) | Real | What one service answered to 50 names on both builds, one at a time, and to a list of ten as in a paper. The releases of the data stand at the top. |
| [gene/replies.json](gene/replies.json) | Real | What one service answered about seven genes, with every page of their variants: a small gene, one of two pages with variants on both X and Y, both builds, one that the service calls by another name, two without variants, and an unknown name. |
| [transcripts/mixed-batch.json](transcripts/mixed-batch.json) | Real | Rule 1, the *CFAP74* overlap below and a reference mismatch. |
| [transcripts/overlap.json](transcripts/overlap.json) | Real | Rule 1, RefSeq *CFAP74* in intron 1 of 38. MANE Select NM_001304360.2 (ENST00000682832.2) precedes NM_001304360.1. |
| [transport/cases.json](transport/cases.json) | Invented | Shared wire-level failure, redirect, size limit, and gzip cases run by Rust, Python, TypeScript, and R. |
| [validate/mismatch.json](validate/mismatch.json) | Real | Rule 1, GRCh38 NC_000001.11 has G at 942934 where the input states A. |
| [validate/mixed-batch.json](validate/mixed-batch.json) | Real | Rule 1, NC_000001.11 at 942934 and a deletion over the service limit. |

[Effects](effects.json) records a GRCh37 annotation batch from December 28, 2026 with `names.consequence` and `names.so_terms`. The service gave both synonymous variants SO:0001819. To test a service that distinguishes a retained stop, the command test substitutes SO:0001567 for the TP53 row in memory.

[Warnings](warnings.json) records GRCh37 batches from the service for the four transcript names, five VCF alleles including two at the same position, and three searches by protein. Each batch used the inputs shown in its rows and the default fields.

## Another change at the same place

[at-place.json](at-place.json) uses replies recorded on December 28, 2026. The service used for recording had no `at_place` yet. For the two replacements with an `other_bases` note we substituted the documented ClinVar miss and, where counts are available, the documented gnomAD `not_covered` reply. The other answers are recorded. Beside `no_match`, `at_place.message` explains whose record this may be, `address` opens the genomic place and `hgvs_c` names the change there when known.

## Genes and numbers

On December 28, 2026 we recorded [a projection with the gene](map/protein-gene.json), [a check with the wrong gene](validate/wrong-gene.json) and [the changes under rs334](search/number.json). Each request sent the reply's `input` as `variant` and `GRCh38` as `assembly`. On January 1, 2027 we recorded three numbers that ClinVar doesn't list, each as it came, with the fields that the client has no type for yet: [a list from dbSNP alone](search/number-dbsnp.json), [a number that dbSNP merged into another](search/number-merged.json) and [a list with a ClinVar record that lacks the number](search/number-dbsnp-record.json). The 100-name test varies the position in the recorded parse example and deliberately removes one edit.
