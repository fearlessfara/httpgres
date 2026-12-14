# HTTPgres performance engineering (v0.6)

This document tracks the Phase 0–10 performance programme. **Numbers are never invented** — every figure must come from a recorded run under [`scripts/perf/`](../scripts/perf/) or Criterion benches.

Related artefacts:

- [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json) — Phase 0 baseline (**frozen**; not overwritten by later gap fills)
- [`performance-results.md`](performance-results.md) / [`performance-results.json`](performance-results.json) — post-phase / gap-fill comparisons
- [`perf-runs/`](perf-runs/) — raw tables from gap-fill lab runs (extended matrix, allocators, SDK cold/warm, Criterion excerpts)
- [`benchmarks.md`](benchmarks.md) — earlier multi-transport SELECT 1 harness notes

## Non-negotiables

Preserve HTTP/WS APIs, Neon + native + SDK compatibility, auth/credential isolation, transactions, session isolation, cancel/deadlines, size limits, rate limits, observability, and security. No `unsafe` unless independently justified, documented, tested, and necessary. No new user-facing features. Do not publish, deploy, or cut a release from this workstream until explicitly requested.

## Phases

| Phase | Focus |
|------:|-------|
| 0 | Extended baselines — **done** (frozen Linux lab); gap-fill **extended** suite + c=128/256 recorded on macOS ARM64 lab — **high-c rows before completion PR were incomplete** (workers died on errors; ~15% samples at c=256). Harness now keeps workers alive and reports attempted/completed/success/failed; re-measure with `--duration-secs 30–60` before treating saturated QPS as capacity |
| 1 | Single-pass response serialisation — **done** (`ResponseFormat { Neon, Native }`, one encode pass) |
| 2 | Incremental PostgreSQL row processing — **done** |
| 3 | Eliminate unnecessary allocations and copies — **done** + BoundedWrite / ColumnEncoder direct scalars (alloc bytes/req still tooling-limited) |
| 4 | Connection pool — **done**; recycle **always ROLLBACK** + light `pg_advisory_unlock_all`; expanded isolation tests |
| 5 | Bounded per-connection LRU statement cache — **done** |
| 6 | Batch execution and pipelining — **done** (dedupe + **bounded pipelined prepare misses**) |
| 7 | Type conversion hot paths — **done** (`itoa` / `Number`) |
| 8 | WebSocket bridge buffering — **done** (`Bytes` frames + buffer-size Criterion benches) |
| 9 | SDK performance — **done** (keep-alive + **cold vs warm** benches) |
| 10 | Build/runtime — **done** (thin LTO kept; mimalloc/jemalloc/PGO **evaluated**, not defaulted) |

## Soft objectives (not guarantees)

- −30–50% CPU / request
- −40–60% allocations / request
- −50–75% peak memory on large results
- +25–50% small-query QPS
- +30–60% batch QPS
- −30% saturated p99

## CI smoke thresholds

[`tests/benchmarks/ci-thresholds.json`](../tests/benchmarks/ci-thresholds.json) holds **smoke-only** floors (QPS / p50 / success_rate) checked by the `perf-regression` job in `.github/workflows/ci.yml`. Floors are deliberately loose relative to lab `select_1` @ c=1 numbers in [`performance-results.json`](performance-results.json) so shared runners do not flap. They are not SLOs.

Meaningful base-vs-head comparison lives in [`.github/workflows/perf-compare.yml`](../.github/workflows/perf-compare.yml): **manual / weekly schedule / PRs labeled `perf-compare`** only (not every tiny PR). Artifacts upload JSON + Markdown; breaches default to warn-only on shared runners.

```bash
# Optional sustained window for extended runs (default empty/0 = iteration mode):
HTTPGRES_BENCH_DURATION_SECS=30 ./scripts/perf/run-extended.sh

# Compare a bench JSON file against CI floors:
python3 scripts/perf/check-ci-thresholds.py \
  --results /tmp/perf-regression.json \
  --thresholds tests/benchmarks/ci-thresholds.json

# Machine-readable base vs head comparison:
python3 scripts/perf/compare-bench-results.py \
  --base /tmp/base.json \
  --head /tmp/head.json \
  --json-out /tmp/compare.json \
  --md-out /tmp/compare.md \
  --warn-only
```

## How to reproduce

```bash
# Postgres 16+ with examples/docker-compose/init.sql roles (or docker compose up -d postgres)
./scripts/perf/run-baseline.sh

# Fuller matrix (c through 256 + rows_10000 / batch_100):
./scripts/perf/run-extended.sh

# Allocator A/B (does not flip the default):
./scripts/perf/compare-allocators.sh

# SDK cold vs warm (gateway must be up):
./scripts/perf/run-sdk-cold-warm.sh

# Optional PGO / heaptrack / flamegraph (skip cleanly if tooling missing):
./scripts/perf/run-pgo-eval.sh
./scripts/perf/run-alloc-profile.sh
```

Serverless SDK guidance (keep-alive, batch, diagnostics, autoBatch deferral): [`serverless.md`](serverless.md).

Criterion micros:

```bash
cargo bench -p httpgres-benchmarks --bench hot_path
cargo bench -p httpgres-benchmarks --bench smoke
```

## Workloads

Implemented in `tests/benchmarks/src/workloads.rs`:

`select_1`, `param_select`, `prep_cache_hit`, `prep_cache_miss`, `rows_{10,100,1000,10000}`, `wide_rows`, `json_jsonb`, `types_mixed`, `arrays`, `insert`, `update`, `insert_returning`, `batch_{5,10,50,100}`, `mixed_rw`, `multi_cred`, `response_limit_reject`, `pool_saturation`.

Suites: `smoke`, `core`, `quick-baseline`, `extended`, `baseline`.

## Transports

`direct_postgres`, `direct_postgres_prepared`, `pgbouncer` (optional), `httpgres_http1_neon`, `httpgres_http2_neon`, `httpgres_native_v1`, `httpgres_official_client`, `httpgres_websocket_bridge`.

## Metrics

Warm p50 / p95 / p99 / p99.9, QPS = `success / wall_secs`, request counters (`attempted` / `completed` / `success` / `failed`), `sample_completion_pct` (iteration mode), `sustained_concurrency` (Little’s-law approx), gateway RSS / CPU deltas when `HTTPGRES_BENCH_GATEWAY_PID` is set. Workers stay alive after request failures.

**Honesty:** rows with `Samp%` ≪ 100% or high `failed` are incomplete loads — do not treat as saturated capacity. Prefer `--duration-secs 30` (or 60) for high-c saturation studies. Same-host Linux before/after for the final completion code is still pending when only macOS lab numbers exist.

**Not claimed without tooling:** per-request heap allocations/bytes (heaptrack/DHAT skipped when absent — see [`perf-runs/alloc-profile.md`](perf-runs/alloc-profile.md)). Criterion covers encode/copy micros; flamegraphs skipped unless `cargo-flamegraph` is installed. WS `BytesMut` ownership changes only land after a measured win.
