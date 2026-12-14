heaptrack: SKIPPED (not installed)
cargo-flamegraph: SKIPPED (install: cargo install flamegraph)
dhat: SKIPPED (no target/dhat artefacts; use dhat-rs in a dedicated profile if needed)
# Allocation / flamegraph tooling

Captured UTC: 20261214T165636Z

heaptrack: SKIPPED (not installed)
cargo-flamegraph: SKIPPED (install: cargo install flamegraph)
dhat: SKIPPED (no target/dhat artefacts; use dhat-rs in a dedicated profile if needed)

Per-request allocation counts/bytes are **not invented**. When tooling is
absent, docs must say so. Criterion `hot_path` benches cover micro encode/copy
costs; RSS/CPU deltas come from `httpgres-bench` resource sampling.
