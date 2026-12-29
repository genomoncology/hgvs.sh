# What an answer means

This holds for the command and for every language. The table at the end has the names that your language uses.

## At a glance

The answer about one variant starts with a line for each kind of evidence: what was found, what to beware of, and who says so. Each line can be opened for the rest. **What stands under `nothing_found` was searched,** so nothing is known there about this change. **What stands under `not_held` wasn't,** because the service doesn't have it. There may be some.

## The names

- **The name can differ from yours.** You get the standard name. If you name a transcript, you get that one, also in an older version such as `NM_004333.5`. For a position you get the gene's default transcript, or all of them if it has none.
- **Several DNA changes can give one protein change.** A search for `BRAF V600E` lists them all. When one stands out, the service names it in `answer` and says why. You decide whether it fits.
- **Parentheses mark a prediction.** `p.(Val600Glu)` follows from the DNA. Nobody has to have seen the protein.
- **A typo can be another real variant.** That is answered without a warning, so look at the gene and the protein.

## The genome build

An address such as `GRCh37-17-7577094-G-A` gives the build, chromosome, position, reference and replacement. The build travels with the row, even when a list mixes builds. If you choose a build for the call, the service refuses rows that name the other one. A position without a build defaults to GRCh38. With the wrong build, a position is refused, names another variant, or seems to have no record.

The service may return an `address` such as `/variant/GRCh37-17-7577094-G-A`. Use the path as returned. Long changes can have a genomic HGVS name in the path. The chromosome accession supplies the build even for a long name such as `NC_000007.13:g.140453137_140453187del` or a name with a transcript such as `NC_000007.13(NM_004333.6):c.1799T>A`. Both name GRCh37. The mitochondrial accession `NC_012920.1` is shared by both builds. A search candidate on both X and Y can also have `address_on_y` (`addressOnY` in Node). Earlier services may omit these fields. R keeps paths in columns and uses `NA` for a missing path, including after `hgvs_flatten()`.

## What ClinVar says

ClinVar can classify a variant in three ways:

- `germline` is about inherited disease.
- `somatic_clinical_impact` is about the clinical impact on a tumor.
- `oncogenicity` is about causing cancer.

**A tumor tier is about a use:** diagnosis, outlook or a drug. "Tier I - Strong" can also stand for resistance to a drug, so never show it alone. The numbers behind a use count submissions.

**"Pathogenic" as a word finds too much.** "Conflicting classifications of pathogenicity" has it too, and means that laboratories disagree. ClinVar also joins two into "Pathogenic/Likely pathogenic".

## When ClinVar has no record

- **No record doesn't mean harmless.** We found no record of this exact change on this genome build. The other build may have one. Each answer names the month of our copy.
- **ClinVar has some changes only together with others,** or as a haplotype such as CYP2C19\*10. The answer says so, with the numbers of the records. The classification there isn't about your change alone.
- **ClinVar lists some names for another change** than the one that the name means. The answer has the number of that record. Look at it before the classification.

## What it is for, and what is sent

The answers are for research only, not for commercial or clinical use. Don't decide on anyone's care from them. Lookups go to the service you choose. Check `url` in `hgvs config show` and any address set in your program. The default service, `https://hgvs.sh`, doesn't keep your variants. Other services have their own rules.

## The names in your language

| | Python | Node.js | R | Rust |
| --- | --- | --- | --- | --- |
| What the variant is at a glance | `answer.summary` | `answer.summary` | `answer$summary[[1]]` | `answer.summary` |
| Everything behind one line of it | `client.open_line(answer, line)` | `client.openLine(answer, line)` | `hgvs_open_line(answer, 1)` | `client.open_line(&answer, line)` |
| A classification in words, with its use | `classification.summary()` | `classificationSummary(classification)` | `clinvar_classifications` and `clinvar_statements` | `classification.summary()` |
| Only together with others | `clinvar.elsewhere()` | `clinvarElsewhere(clinvar)` | `clinvar_status` | `clinvar.elsewhere()` |
| The numbers of those records | `clinvar.only_together`, `clinvar.as_haplotype` | `clinvar.onlyTogether`, `clinvar.asHaplotype` | `attr(answer$clinvar[[1]], "only_together")`, or `"as_haplotype"` | `clinvar.elsewhere_in_full(None)` |
| No record of this change alone | `clinvar.records` is `None` | `clinvar.status` is `no_match` | `clinvar_variant_id` is empty. Check `clinvar_status` for a haplotype | `ClinVar::Empty { .. }` |
| A record at this place that may describe another change | `clinvar.at_place` | `clinvar.atPlace` | `attr(answer$clinvar[[1]], "at_place")` | `clinvar.at_place()` |
| Your name, listed for another change | `clinvar.listed_by_name` | `clinvar.listedByName` | `note` | `clinvar.listed_by_name()` |
| The month of the copy | `releases` | `releases` | `releases` | `releases` |

In R, use one original row of `hgvs_annotate()` for `hgvs_open_line(answer, 1)` and `answer$clinvar[[1]]`. Use `hgvs_flatten()` for the plain columns. It turns the summary into text. The command says all of this in words.
