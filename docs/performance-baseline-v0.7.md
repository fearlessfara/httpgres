# HTTPgres v0.7 Phase 0 performance baseline

**Real measurements only — never fabricated.** Frozen **before** v0.7 production-code changes on `perf/v0.7-pooling-observability`.

Does **not** overwrite the v0.6 Phase 0 baseline ([`performance-baseline.md`](performance-baseline.md)).

Machine-readable twin: [`performance-baseline-v0.7.json`](performance-baseline-v0.7.json).  
Host fingerprint: [`performance-host-v0.7.txt`](performance-host-v0.7.txt).  
Raw run: [`perf-runs/v07-phase0/`](perf-runs/v07-phase0/).

## Lab

| Item | Value |
|------|-------|
| Git commit (pre-change) | `7b4df79c0748879e0e26900bf9601a22452b723a` (origin/main after PR #21+#22) |
| Captured (UTC) | 2026-12-14T18:29:39Z |
| Host | Darwin 27.2.0, Apple M3, 8 CPU, 16 GiB RAM |
| rustc | 1.100.1 (20ddd0171 2026-11-25) |
| PostgreSQL | 16.16 (Docker `postgres:16`), loopback |
| Gateway | `target/release/httpgres`, `--trusted-local`, max connections 200, max response 4 MiB, max batch 100 |
| Suite | `quick-baseline` |
| Iterations / worker | 40 (heavy workloads clamped by harness) |
| Concurrency | 1, 4, 16 |
| Transports | `direct_postgres`, `direct_postgres_prepared`, `httpgres_http1_neon`, `httpgres_native_v1` |
| PgBouncer | skipped (`HTTPGRES_BENCH_PGBOUNCER_PORT=0`) |
| Result rows | 214 |

Timezone note: captured afternoon of **14 Dec 2026 Europe/London** (UTC same day).

## Headline warm path (`select_1`, concurrency=1)

| Transport | p50 (µs) | p99 (µs) | QPS | Gateway RSS (kB) |
|-----------|---------:|---------:|----:|-----------------:|
| direct_postgres | 380 | 512 | 1994.6 | 9584 |
| direct_postgres_prepared | 92 | 139 | 6572.4 | 9584 |
| httpgres_http1_neon | 195 | 2397 | 2786.5 | 10992 |
| httpgres_native_v1 | 189 | 772 | 4564.8 | 12224 |

Exact percentiles for all rows are in the JSON (`results[].warm`).

## Interpreting later phases

Compare post-change runs in `docs/performance-results-v0.7.md` (when produced) against this file. Prefer the same suite flags, release builds, and warm iterations. Do not mix debug builds into deltas. Do not overwrite this baseline when updating results.
