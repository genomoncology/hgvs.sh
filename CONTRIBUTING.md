# Contributing

- **Build:** `cargo build --locked --workspace` (requires Rust 1.95+).
- **Test Rust and the CLI:** `cargo test --locked --workspace`.
- **Test the packages:** `python3 sdk/python/scripts/run_tests.py` (Python + `maturin` + `uv`), `python3 sdk/typescript/scripts/run_tests.py` (Node.js 22+), and `python3 sdk/r/scripts/run_tests.py` (R 4.2+).
- **Try the examples:** `https://hgvs.sh` isn't live yet, so set `HGVS_URL` (or pass `--url`) to a compatible service of your own before running commands or guide snippets.
- **Pull requests:** changes are reviewed and tested and then incorporated into a release commit rather than merged directly in this repository. With your agreement, that release commit credits you in a `Co-authored-by` line and your pull request is closed with a link to it.
- **Issues:** open an issue on GitHub for bugs or questions, or follow [SECURITY.md](SECURITY.md) for security problems.
