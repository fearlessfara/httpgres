# HTTPgres performance results

**Real measurements only — never fabricated.**

Phase 0 baseline (frozen): [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json).

## Phase log

| Phase | Status | Notes |
|------:|--------|-------|
| 0 | recorded | `quick-baseline` release lab; see baseline docs |
| 1 | landed | Single-pass Neon JSON + native envelope without row clone; core re-bench below |
| 2–10 | pending | |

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
