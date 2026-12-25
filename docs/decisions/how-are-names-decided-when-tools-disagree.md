# How are names decided when tools disagree?

**Answer:** The service decides every name, and this client reports it unchanged. The service works to these rules.

1. **Follow the written HGVS recommendations,** applied to the exact reference sequence version in the description. One option steps outside them: `normalize` with `5prime` gives a left-shifted spelling, which is not the HGVS name.
2. **When other tools disagree with each other, the written recommendation decides,** not the most common answer.
3. **When the recommendations are silent or unclear, keep the established answer** and list the case, so that a name does not change without a reason.
4. **When nothing outside confirms a protein, give none.** The reply says `absent` and not a guess.

An answer is confirmed by the text of the recommendations, by a record from NCBI or ClinVar, or by an independent tool. Two tools that share their code count as one.

Each expected answer that a test adds or changes names the rule and the source that it rests on.

**Why:** Tools give different names for the same variant. Written rules settle each case the same way, and an outside source keeps us from confirming our own mistakes. In force since December 19, 2026.

The [Biocommons guide](../migrate-from-biocommons.md#what-will-differ) lists the known differences from that tool.
