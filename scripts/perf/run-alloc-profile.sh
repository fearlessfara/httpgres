#!/usr/bin/env bash
# Optional allocation / flamegraph tooling. Skips cleanly when unavailable.
# Never invents numbers.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
RUN_DIR="${HTTPGRES_PERF_RUN_DIR:-/tmp/httpgres-perf/allocprof-${STAMP}}"
mkdir -p "$RUN_DIR"
OUT="$RUN_DIR/alloc-profile.md"

{
  echo "# Allocation / flamegraph tooling"
  echo
  echo "Captured UTC: ${STAMP}"
  echo
} >"$OUT"

if command -v heaptrack >/dev/null 2>&1; then
  echo "heaptrack: available ($(heaptrack --version 2>&1 | head -1))" | tee -a "$OUT"
else
  echo "heaptrack: SKIPPED (not installed)" | tee -a "$OUT"
fi

if command -v cargo-flamegraph >/dev/null 2>&1 || cargo flamegraph -h >/dev/null 2>&1; then
  echo "cargo-flamegraph: available" | tee -a "$OUT"
else
  echo "cargo-flamegraph: SKIPPED (install: cargo install flamegraph)" | tee -a "$OUT"
fi

# dhat is a crate feature / profiler; record absence of artefacts.
if [[ -d target/dhat ]]; then
  echo "dhat artefacts: present under target/dhat" | tee -a "$OUT"
else
  echo "dhat: SKIPPED (no target/dhat artefacts; use dhat-rs in a dedicated profile if needed)" | tee -a "$OUT"
fi

{
  echo
  echo "Per-request allocation counts/bytes are **not invented**. When tooling is"
  echo "absent, docs must say so. Criterion \`hot_path\` benches cover micro encode/copy"
  echo "costs; RSS/CPU deltas come from \`httpgres-bench\` resource sampling."
} >>"$OUT"

cat "$OUT"
