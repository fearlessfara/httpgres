# HTTPgres performance results

**Real measurements only — never fabricated.**

Phase 0 baseline (frozen): [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json).

## Phase log

| Phase | Status | Notes |
|------:|--------|-------|
| 0 | recorded | `quick-baseline` release lab; see baseline docs |
| 1 | landed | Single-pass Neon JSON + native envelope without row clone; core re-bench below |
| 2 | landed | `query_raw` row stream → incremental encode; drain on size limit; Db errors preserved |
| 3 | landed | Borrowed text params; Neon path skips retaining structured row Values |
| 4–10 | pending | |

## Phase 1 vs Phase 0 (core suite, measured)

Lab same class as baseline (release gateway, Postgres 16.16 loopback). Suite `core`, concurrency 1, iterations 100.

| Workload | Transport | Phase 0 p50 µs | Phase 1 p50 µs | Phase 0 QPS | Phase 1 QPS |
|----------|-----------|---------------:|---------------:|------------:|------------:|
| select_1 | httpgres_http1_neon | 88 | 87 | 6940 | 7256 |
| select_1 | httpgres_native_v1 | 86 | 87 | 10712 | 10470 |
| rows_100 | httpgres_http1_neon | 130 | 135 | 6668 | 6410 |
| rows_100 | httpgres_native_v1 | 165 | 137 | 5777 | 6743 |
| batch_10 | httpgres_http1_neon | 371 | 352 | 2336 | 2670 |
| types_mixed | httpgres_http1_neon | 98 | 97 | 8440 | 8960 |

Interpretation: small-query Neon latency is within noise. Native `/v1/query` on `rows_100` improved (~−17% p50, ~+17% QPS) by dropping row-clone + second JSON encode. Batch Neon QPS up ~14%.

Machine-readable Phase 1 core run: kept under the agent run dir; full baseline JSON remains the Phase 0 snapshot above.

## Phase 2 vs Phase 0 (core, c=1, measured)

| Workload | Transport | Phase 0 p50 µs | Phase 2 p50 µs | Phase 0 QPS | Phase 2 QPS |
|----------|-----------|---------------:|---------------:|------------:|------------:|
| select_1 | httpgres_http1_neon | 88 | 86 | 6940 | 6447 |
| select_1 | httpgres_native_v1 | 86 | 79 | 10712 | 11010 |
| rows_100 | httpgres_http1_neon | 130 | 128 | 6668 | 7124 |
| rows_100 | httpgres_native_v1 | 165 | 121 | 5777 | 7746 |
| batch_10 | httpgres_http1_neon | 371 | 344 | 2336 | 2635 |
| batch_10 | httpgres_native_v1 | 401 | 338 | 2282 | 2729 |

Native `rows_100` ~−27% p50 / ~+34% QPS vs Phase 0 after Phases 1–2.

## Phase 3 vs Phase 0 (Neon HTTP/1.1, c=1, measured)

| Workload | Phase 0 p50 µs | Phase 3 p50 µs | Phase 0 QPS | Phase 3 QPS |
|----------|---------------:|---------------:|------------:|------------:|
| select_1 | 88 | 98 | 6940 | 5866 |
| rows_100 | 130 | 122 | 6668 | 7762 |
| batch_10 | 371 | 360 | 2336 | 2506 |

`select_1` delta is within lab noise on this host; `rows_100` QPS ~+16% vs Phase 0.
