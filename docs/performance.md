# HTTPgres performance engineering (v0.6)

This document tracks the Phase 0–10 performance programme. **Numbers are never invented** — every figure must come from a recorded run under [`scripts/perf/`](../scripts/perf/) or Criterion benches.

Related artefacts:

- [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json) — Phase 0 baseline (frozen before production-code changes)
- [`performance-results.md`](performance-results.md) / [`performance-results.json`](performance-results.json) — post-phase comparisons
- [`benchmarks.md`](benchmarks.md) — earlier multi-transport SELECT 1 harness notes

## Non-negotiables

Preserve HTTP/WS APIs, Neon + native + SDK compatibility, auth/credential isolation, transactions, session isolation, cancel/deadlines, size limits, rate limits, observability, and security. No `unsafe` unless independently justified, documented, tested, and necessary. No new user-facing features. Do not publish, deploy, or cut a release from this workstream until explicitly requested.

## Phases

| Phase | Focus |
|------:|-------|
| 0 | Extended baselines (workloads × transports × concurrency) — **done** |
| 1 | Single-pass response serialisation — **done** (see results) |
| 2 | Incremental PostgreSQL row processing — **done** |
| 3 | Eliminate unnecessary allocations and copies — **done** |
| 4 | Connection pool optimisation — **done** (skip clean-path ROLLBACK) |
| 5 | Bounded per-connection LRU statement cache — **done** |
| 6 | Batch execution and pipelining — **done** (prepare dedupe) |
| 7 | Type conversion hot paths — **done** (`itoa` / `Number`) |
| 8 | WebSocket bridge buffering — **done** (`Bytes` frames) |
| 9 | SDK performance (Rust / TS / Python) — **done** (keep-alive) |
| 10 | Build/runtime — **done** (thin LTO + `codegen-units=1`) |

After each phase: run tests + benches, compare to Phase 0, record CPU/mem/latency, revert worthless changes.

## Soft objectives (not guarantees)

- −30–50% CPU / request
- −40–60% allocations / request
- −50–75% peak memory on large results
- +25–50% small-query QPS
- +30–60% batch QPS
- −30% saturated p99

## How to reproduce Phase 0

```bash
# Postgres 16+ with examples/docker-compose/init.sql roles
./scripts/perf/run-baseline.sh

# Smaller matrix while iterating:
HTTPGRES_PERF_SUITE=core HTTPGRES_PERF_CONCURRENCY=1,4,16 ./scripts/perf/run-baseline.sh

# Full catalogue (long):
HTTPGRES_PERF_SUITE=baseline HTTPGRES_PERF_CONCURRENCY=1,4,16,32,64,128,256 ./scripts/perf/run-baseline.sh
```

Criterion micro-smoke (stats helper; not a substitute for the suite):

```bash
cargo bench -p httpgres-benchmarks --bench smoke
```

## Workloads

Implemented in `tests/benchmarks/src/workloads.rs`:

`select_1`, `param_select`, `prep_cache_hit`, `prep_cache_miss`, `rows_{10,100,1000,10000}`, `wide_rows`, `json_jsonb`, `types_mixed`, `arrays`, `insert`, `update`, `insert_returning`, `batch_{5,10,50,100}`, `mixed_rw`, `multi_cred`, `response_limit_reject`, `pool_saturation`.

## Transports

`direct_postgres`, `direct_postgres_prepared`, `pgbouncer` (optional), `httpgres_http1_neon`, `httpgres_http2_neon`, `httpgres_native_v1`, `httpgres_official_client`, `httpgres_websocket_bridge`.

## Metrics

Warm p50 / p95 / p99 / p99.9, QPS (RPS), error rate, optional gateway RSS / CPU jiffies from `/proc` when `HTTPGRES_BENCH_GATEWAY_PID` is set. Allocation and flamegraph tooling (DHAT / heaptrack) are used in later phases on hot paths; Criterion covers microbenchmarks.
