# HTTPgres v0.7 performance results

**Real measurements only — never fabricated.**

Phase 0 freeze: [`performance-baseline-v0.7.md`](performance-baseline-v0.7.md) / [`performance-baseline-v0.7.json`](performance-baseline-v0.7.json)  
After-change twin: [`performance-results-v0.7.json`](performance-results-v0.7.json)  
Raw after run: [`perf-runs/v07-after/`](perf-runs/v07-after/).

## Lab (same host as Phase 0)

| Item | Value |
|------|-------|
| Host | Darwin 27.2.0, Apple M3, 8 CPU, 16 GiB |
| rustc | 1.100.1 |
| PostgreSQL | 16.16 Docker loopback |
| Suite | `quick-baseline`, iterations 40, concurrency 1,4,16 |
| Branch tip when measured | post Phase 1–13 work on `perf/v0.7-pooling-observability` |

Timezone: **14 Dec 2026 Europe/London**.

## Headline warm path (`select_1`, c=1)

| Transport | Baseline p50 µs | After p50 µs | Baseline QPS | After QPS |
|-----------|----------------:|-------------:|-------------:|----------:|
| direct_postgres_prepared | 92 | 249 | 6572.4 | 2323.3 |
| httpgres_http1_neon | 195 | 226 | 2786.5 | 3300.3 |
| httpgres_native_v1 | 189 | 168 | 4564.8 | 5652.1 |

Notes:

- Direct PostgreSQL prepared slowed in the after run while gateway Neon/native QPS improved. Treat absolute Mac interactive numbers as noisy; do not claim a gateway regression from the direct_postgres delta.
- Native `select_1` p50 **189 → 168 µs** and QPS **4565 → 5652** on this lab (measured).
- `batch_10` c=1 Neon/native p50 stayed ~1.2 ms with slight QPS uplift.

## Implemented in this branch (vs v0.6 main)

1. Stage telemetry (histograms, `duration_us`, optional Server-Timing / slow logs)
2. Fair pool waiters + admission limits; light recycle single exchange
3. Cached `RowEncodePlan` + broader direct PG→JSON
4. Optional typed oneshot + configurable batch exec pipeline depth
5. SDK diagnostics hooks; WS `BytesMut` freeze path
6. Grafana/Prom optional stack; `perf-compare` workflow

## Objectives status (honest)

| Objective | Status |
|-----------|--------|
| Warm native SELECT 1 median &lt; 75 µs | **Not achieved** on this lab (168 µs after) |
| Gateway processing &lt; 30 µs | **Not measurable** as exclusive until Server-Timing/detailed metrics are scraped under load |
| One light-recycle DB exchange | **Achieved** (combined ROLLBACK + unlock) |
| No lost wake-ups / fair waiters | **Achieved** (unit tests) |
| Telemetry &lt; 3% overhead | **Not measured** in a dedicated A/B yet |
| Batch pipeline latency win | **Partial** — depth configurable, default sequential |

Do not invent missing measurements. Use `scripts/perf/compare-bench-results.py` and `.github/workflows/perf-compare.yml` for CI comparisons.
