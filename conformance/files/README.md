# Shared file cases

Each folder holds one VCF file, any PED file and lookup replies it uses, and a `cases.json` file with questions and hand-worked answers. No file names a command, a function or a button.

The VCFs, PED files and lookup replies here are invented by hand for offline checks, not recorded from a real service. Every answer in `cases.json` carries a `how` line that says how it was worked out by hand.

## Shape of `cases.json`

- `file`: VCF filename in this folder.
- `ped`, `roles`, `sample`, `assembly`, `transcripts`: optional defaults for opening the file (`ped` is a filename in this folder; a case may override any of them, and `ped: null` clears the folder's default PED).
- `replies`: optional filename of a JSON map of `CHROM|POS|REF|ALT` to invented lookup replies. A folder without `replies` can't be run offline for `effects` or any `within` filter that looks up variants.
- `cases`: list of questions, each with `name`, `how`, `kind` (`family`, `tumor_normal`, `shares` or `effects` — domain names, not one package's), optional `within` filter, optional `who` (`child` or `tumor`, for `shares`/`effects` when a file has both), and either `expected` final answer or `expectedError` (`code` and `why`) when the call must be refused.

Every circle count (`whole`, `parts`, `unsettled`, `none`, `passedTumorOnly`) and every bar count (`total`, `bars`, `notCounted`, `unknown`) in `expected` carries the filter line that lists the exact variants it counted.
