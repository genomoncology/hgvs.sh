# Which mitochondrial rows does `hgvs vcf` look up?

**Answer:** Only rows on NC_012920.1, which has 16,569 bases.

| The header's length for `M` or `MT` | GRCh38 | GRCh37 |
|---|---|---|
| 16569 | Look up | Look up |
| Any other length | Not looked up | Not looked up |
| Not stated | Look up | Look up when the row says `MT`, not when it says `M` or `chrM` |

A row that isn't looked up passes through unchanged, and the summary counts it and says why. The length for `M` is never evidence for a build. Positions are not converted between the two sequences. When `--force-assembly` overrules the header's contig lengths, its length for `M` or `MT` counts as not stated.

**Why:** UCSC's hg19 calls an older sequence `chrM`: NC_001807, 16,571 bases. The positions differ, so a row could get another variant's ClinVar record with no warning. Product decision, December 19, 2026.

**Source:** the note on chrM at <https://hgdownload.soe.ucsc.edu/goldenPath/hg19/bigZips/>, and `hg19.chrom.sizes` there.
