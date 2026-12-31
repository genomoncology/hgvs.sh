# Third-Party Sources and Licenses

This repository is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The sections below record third-party code, algorithms, data sources and dependencies used in the client and its test fixtures.

## Adapted code

| What | Source | License | Where used |
|---|---|---|---|
| C FFI registration and unwind-safe result wrapper (`handle_result`, `R_init_hgvssh`) | `savvy` 0.11.0 by Hiroaki Yutani (<https://github.com/yutannihilation/savvy/>) | MIT (full text below) | `sdk/r/src/init.c`, `sdk/r/src/api.h`, `sdk/r/Cargo.toml` |
| `civil_from_days` calendar conversion algorithm | Howard Hinnant (<https://howardhinnant.github.io/date_algorithms.html>) | Public domain (<https://howardhinnant.github.io/date_algorithms.html>) | `crates/hgvs-sdk/src/core/excel/date.rs` |

### `savvy` (MIT License)

```text
MIT License

Copyright (c) 2023 savvy authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## External rules, ontologies and public data

| What | Source | License | Where used |
|---|---|---|---|
| Open-access supplement rows (2 papers): PMC12789714 (Schwantes-An et al., `10.1111/liv.70486`), PMC12968325 (Drackley et al., `10.1155/humu/8001520`) | PubMed Central open-access supplements | CC BY 4.0 (<https://creativecommons.org/licenses/by/4.0/>) | `crates/hgvs-cli/tests/check_table/papers.rs` |
| Open-access supplement rows (2 papers): PMC12920522 (Zhao et al., `10.3389/fmed.2026.1741795`), PMC12995187 (Moushib et al., `10.3389/fgene.2026.1713299`) | PubMed Central open-access supplements | CC BY | `crates/hgvs-cli/tests/check_table/papers.rs` |
| `well_read` quality, depth and allele-balance limits (numbers only; no code taken) | `slivar` (<https://github.com/brentp/slivar/blob/master/js/slivar-functions.js>) | MIT, © 2018 Brent Pedersen (<https://raw.githubusercontent.com/brentp/slivar/master/LICENSE>) | `crates/hgvs-sdk/src/core/vcf/family.rs`, `docs/details.md` |
| Sequence Ontology consequence terms and `SO:` codes | The Sequence Ontology (<https://www.sequenceontology.org/>) | CC BY 4.0 (<https://raw.githubusercontent.com/The-Sequence-Ontology/SO-Ontologies/master/LICENSE>) | `crates/hgvs-sdk/src/core/vcf/reply.rs`, `conformance/` |
| Human gene symbols, with earlier and other names | HGNC (<https://www.genenames.org/>) | CC0 (<https://www.genenames.org/about/license/>) | `crates/hgvs-sdk/src/core/table/genes.txt` |
| Other names of human genes | NCBI Gene (<https://www.ncbi.nlm.nih.gov/gene/>) | Public domain; NCBI sets no restrictions itself (<https://www.ncbi.nlm.nih.gov/home/about/policies/>) | `crates/hgvs-sdk/src/core/table/genes.txt` |
| gnomAD exome allele counts and frequencies (release 4.1) | gnomAD (<https://gnomad.broadinstitute.org/>) | CC0 for exomes and genomes (<https://raw.githubusercontent.com/broadinstitute/gnomad-browser/main/browser/about/policies/terms.md>) | `conformance/annotate/gnomad*.json`, `crates/hgvs-cli/tests/check_table/replies.json` |
| ClinVar classifications, conditions and submissions (2026_May) | NCBI ClinVar (<https://www.ncbi.nlm.nih.gov/clinvar/>) | NCBI sets no restrictions itself, and submitters may claim rights (<https://www.ncbi.nlm.nih.gov/home/about/policies/>) | `conformance/`, `crates/hgvs-cli/tests/` |
| RefSeq and MANE transcript accessions and placements | NCBI RefSeq and MANE (<https://www.ncbi.nlm.nih.gov/refseq/MANE/>) | NCBI sets no restrictions itself, and submitters may claim rights (<https://www.ncbi.nlm.nih.gov/home/about/policies/>) | `conformance/`, `crates/hgvs-cli/tests/` |
| Pseudoautosomal region coordinates | GRC through NCBI (<https://www.ncbi.nlm.nih.gov/grc/human>) | NCBI sets no restrictions itself, and submitters may claim rights (<https://www.ncbi.nlm.nih.gov/home/about/policies/>) | `crates/hgvs-sdk/src/core/vcf/family.rs` |
| `hg19` `chrM` length and Y pseudoautosomal notes | UCSC (<https://hgdownload.soe.ucsc.edu/>) | Almost all of its data is free for any use (<https://genome.ucsc.edu/conditions.html>) | `docs/details.md`, `docs/decisions/which-mitochondrial-rows-does-hgvs-vcf-look-up.md` |
| Mitochondrial variant example `m.3243A>G` on rCRS `NC_012920.1` | MITOMAP (<https://www.mitomap.org/>) | One published fact with its source (no license claimed) | `conformance/normalize/mitochondrial.json`, `conformance/README.md` |
| Minimum group allele-number threshold (2,000 alleles) | ClinGen (<https://pmc.ncbi.nlm.nih.gov/articles/PMC6188666/>) | One published fact with its source (no license claimed) | `crates/hgvs-sdk/src/core/vcf/frequency.rs`, `docs/details.md` |

## Software dependencies

Licenses below are taken from the locked crate manifests in `Cargo.lock` and `sdk/typescript/package-lock.json`.

### Direct Rust crates

| Crate | Version | License | Source |
|---|---|---|---|
| `clap` | 4.6.10 | MIT OR Apache-2.0 | <https://github.com/clap-rs/clap> |
| `clap_complete` | 4.6.11 | MIT OR Apache-2.0 | <https://github.com/clap-rs/clap> |
| `clap_mangen` | 0.2.33 | MIT OR Apache-2.0 | <https://github.com/clap-rs/clap> |
| `ctrlc` | 3.5.4 | MIT OR Apache-2.0 | <https://github.com/Detegr/rust-ctrlc> |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 | <https://github.com/rust-lang/flate2-rs> |
| `httpdate` | 1.0.3 | MIT OR Apache-2.0 | <https://github.com/pyfisch/httpdate> |
| `log` | 0.4.35 | MIT OR Apache-2.0 | <https://github.com/rust-lang/log> |
| `memchr` | 2.8.4 | Unlicense OR MIT | <https://github.com/BurntSushi/memchr> |
| `neon` | 1.1.2 | MIT/Apache-2.0 | <https://github.com/neon-bindings/neon> |
| `pyo3` | 0.29.3 | MIT OR Apache-2.0 | <https://github.com/PyO3/pyo3> |
| `quick-xml` | 0.43.0 | MIT | <https://github.com/tafia/quick-xml> |
| `ratatui` | 0.30.2 | MIT | <https://github.com/ratatui/ratatui> |
| `rawzip` | 0.5.3 | MIT | <https://github.com/nickbabcock/rawzip> |
| `rustix` | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | <https://github.com/bytecodealliance/rustix> |
| `rustyline` | 19.0.0 | MIT | <https://github.com/kkawakam/rustyline> |
| `same-file` | 1.0.6 | Unlicense/MIT | <https://github.com/BurntSushi/same-file> |
| `savvy` | 0.11.0 | MIT | <https://github.com/yutannihilation/savvy/> |
| `schemars` | 1.2.3 | MIT | <https://github.com/GREsau/schemars> |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | <https://github.com/serde-rs/serde> |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | <https://github.com/serde-rs/json> |
| `signal-hook` | 0.3.18 | Apache-2.0/MIT | <https://github.com/vorner/signal-hook> |
| `toml` | 1.1.8+spec-1.1.0 | MIT OR Apache-2.0 | <https://github.com/toml-rs/toml> |
| `ureq` | 3.5.0 | MIT OR Apache-2.0 | <https://github.com/algesten/ureq> |

### Transitive Rust crates outside MIT / Apache-2.0

All remaining transitive crates in `Cargo.lock` are licensed under MIT, Apache-2.0, Unlicense, 0BSD or Zlib, except the following:

| Crate | Version | License | Source |
|---|---|---|---|
| `clipboard-win` | 5.5.0 | BSL-1.0 | <https://github.com/DoumanAsh/clipboard-win> |
| `error-code` | 3.4.0 | BSL-1.0 | <https://github.com/DoumanAsh/error-code> |
| `libloading` | 0.8.9 | ISC | <https://github.com/nagisa/rust_libloading/> |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | <https://github.com/briansmith/ring> |
| `rustls-webpki` | 0.103.17 | ISC | <https://github.com/rustls/webpki> |
| `subtle` | 2.6.1 | BSD-3-Clause | <https://github.com/dalek-cryptography/subtle> |
| `target-lexicon` | 0.13.6 | Apache-2.0 WITH LLVM-exception | <https://github.com/bytecodealliance/target-lexicon> |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | <https://github.com/dtolnay/unicode-ident> |
| `untrusted` | 0.9.0 | ISC | <https://github.com/briansmith/untrusted> |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | <https://github.com/bytecodealliance/wasi> |
| `webpki-root-certs` | 1.0.11 | CDLA-Permissive-2.0 | <https://github.com/rustls/webpki-roots> |
| `webpki-roots` | 1.0.11 | CDLA-Permissive-2.0 | <https://github.com/rustls/webpki-roots> |

### Node.js / TypeScript development dependencies (`sdk/typescript/package-lock.json`)

| Package | Version | License |
|---|---|---|
| `@types/node` | 22.20.8 | MIT |
| `typescript` (and `@typescript/typescript-*` platform packages) | 7.1.2 | Apache-2.0 |
