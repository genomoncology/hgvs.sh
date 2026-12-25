# When does a file seem to be on the other genome build?

**Answer:** When all of this holds:

1. At least five variants don't fit the build that was asked for.
2. They are at least a quarter of the variants that were compared with the genome.
3. At least nine in ten of them fit the other build.

**The exit code is another question.** It is 1 as soon as at least three variants don't fit and they are at least a quarter of those compared, whatever the reason. A file in which every fourth base is wrong is wrong itself, and a script must not take its empty table for a result. One or two odd rows never fail, even in a tiny file. Product decision, December 22, 2026. The rule above only decides which explanation the sentence gives.

With fewer it only says how many there are, and what to do *if* the file is on the other build. When the other build doesn't explain the misfits, it says that the bases may be wrong for another reason. If more than half of the misfits fit the other build, it names both possibilities, because one bad row in a small file is enough to break the third rule. It never changes the build by itself.

A variant fits a build when the bases in its REF column are the ones that the genome has there. We compared the REF of all 4,621,027 variants in ClinVar's GRCh37 file of December 15, 2026 with both genomes (UCSC hg19 and hg38), at the same numbers.

| Variants | Fit GRCh37 | Fit GRCh38 too |
|---|---|---|
| All | 100% | 23.6% |
| One base for another | 100% | 24.7% |
| Two or more bases in REF, as in a deletion | 100% | 3.7% |
| Pathogenic or likely pathogenic | 100% | 17.6% |

So a file on the wrong build has about three misfits in four variants, and every one of them fits the other build. A right file has none, apart from rows that are wrong themselves. 0.7% of the variants are the same place on both builds, with the same bases around it. Most of those lie on chromosomes 9, 11 and 19, such as *JAK2* V617F at `chr9:5073770`. That's why the message says that the other answers *may* be about other places.

**Why nine in ten have to fit:** A right file can have wrong bases for another reason. Somebody writes the bases of the gene's strand, and *BRAF*, *KRAS*, *TP53* and *BRCA1* all lie on the minus strand. Or REF and ALT are swapped. Each wrong base then still fits the other build in about one of four cases. The first version of this rule asked only for a quarter of misfits. A review tried it on right files whose bases all came from the other strand, and 33% to 70% of them were called "on the other build", depending on their length. Whoever follows that gets wrong answers with exit code 0.

**Why at least five:** This is how often the rule is wrong when every base in a right file is wrong for another reason, and how often it finds a file on the wrong build. Both are calculated from the shares above.

| Variants looked up | Called "other build" though it isn't | A file on the wrong build is called that | It exits 1 | It has no misfit at all |
|---|---|---|---|---|
| 2 | never | never | never | 5.6% |
| 4 | never | never | 76% | 0.3% |
| 5 | 0.09% | 26% | 91% | 0.07% |
| 6 | 0.02% | 57% | 97% | 0.02% |
| 8 | 0.001% | 90% | 99.7% | 0% |
| 10 | 0.003% | 98.5% | 100% | 0% |
| 20 | 0% | 100% | 100% | 0% |

With four misfits the first number would be 0.4%, and the goal is less than one in 1,000. The price is that a small file on the wrong build is seldom called that. It still gets the sentence, also with `--quiet`, and mostly exit code 1.

**Why the count is of variants looked up:** Those that the filter drops first are never sent, so nobody knows whether they fit. Refusals for anything but the bases don't count either. A row with several alleles counts once, because it has one REF, and as wrong if one of them is.

**Why the header doesn't decide:** It names a build, and some pipelines write the wrong one. `--assembly` still stops at a header that contradicts it, so a script that always says GRCh38 goes on refusing a GRCh37 file. Only `--force-assembly` overrules the header. A VCF that is saved then says so in its header, in a line `##HGVS_read_as`, and the client goes by that line. Product decision, December 22, 2026.
