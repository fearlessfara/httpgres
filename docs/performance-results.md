# HTTPgres performance results

**Real measurements only — never fabricated.**

Phase 0 baseline (frozen): [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json).

## Phase log

| Phase | Status | Notes |
|------:|--------|-------|
| 0 | recorded | `quick-baseline` release lab; see baseline docs |
| 1 | landed | Single-pass Neon JSON + native envelope without row clone |
| 2 | landed | `query_raw` row stream → incremental encode; drain on size limit |
| 3 | landed | Borrowed text params; Neon path skips retaining structured row Values |
| 4 | landed | Skip recycle `ROLLBACK` when checkout left no open txn; `light_skip_rollback` metric |
| 5 | landed | Per-connection LRU stmt cache (evict-one) + `result=evict` metric |
| 6 | landed | Batch prepare dedupe (unique SQL once); batch marks/clears needs_rollback |
| 7 | landed | Hot-path ints/floats via `itoa` + `serde_json::Number` (no `json!`) |
| 8 | landed | WS tcp→ws uses `Bytes::copy_from_slice` (no `to_vec`) |
| 9 | landed | SDK keep-alive: Rust reqwest pool, Python httpx Limits, TS static headers |
| 10 | landed | Release profile: `lto=thin`, `codegen-units=1`, `opt-level=3` |

## Cumulative vs Phase 0 (core suite, c=1, measured)

Lab: release gateway (thin LTO), Postgres 16.16 loopback. Suite `core`, iterations 100, transports Neon HTTP/1.1 + native v1. Run dir `/tmp/httpgres-perf/20261214T161337Z`.

### Neon HTTP/1.1

| Workload | Phase 0 p50 µs | Final p50 µs | Δ p50 | Phase 0 QPS | Final QPS | Δ QPS |
|----------|---------------:|-------------:|------:|------------:|----------:|------:|
| select_1 | 88 | 71 | −19% | 6940 | 12701 | +83% |
| param_select | 90 | 70 | −22% | 8853 | 13292 | +50% |
| prep_cache_hit | 101 | 74 | −27% | 7957 | 8885 | +12% |
| rows_100 | 130 | 97 | −25% | 6668 | 10083 | +51% |
| batch_10 | 371 | 338 | −9% | 2336 | 2849 | +22% |
| types_mixed | 98 | 75 | −24% | 8440 | 12459 | +48% |

### Native `/v1/query`

| Workload | Phase 0 p50 µs | Final p50 µs | Phase 0 QPS | Final QPS |
|----------|---------------:|-------------:|------------:|----------:|
| select_1 | 86 | 70 | 10712 | 13447 |
| rows_100 | 165 | 104 | 5777 | 9425 |
| batch_10 | 401 | 346 | 2282 | 2635 |

Soft objectives (not guarantees): small-query QPS +25–50% met on Neon `select_1` / `param_select` / `rows_100`; batch QPS +22% (below +30–60% soft target on this lab). CPU/alloc/RSS tooling deltas not separately instrumented in this run — latency/QPS above are from the harness with `HTTPGRES_BENCH_GATEWAY_PID` set.

## Earlier phase snapshots

### Phase 1 vs Phase 0 (core, measured)

| Workload | Transport | Phase 0 p50 µs | Phase 1 p50 µs | Phase 0 QPS | Phase 1 QPS |
|----------|-----------|---------------:|---------------:|------------:|------------:|
| select_1 | httpgres_http1_neon | 88 | 87 | 6940 | 7256 |
| rows_100 | httpgres_native_v1 | 165 | 137 | 5777 | 6743 |
| batch_10 | httpgres_http1_neon | 371 | 352 | 2336 | 2670 |

### Phase 2 vs Phase 0 (core, c=1)

| Workload | Transport | Phase 0 p50 µs | Phase 2 p50 µs | Phase 0 QPS | Phase 2 QPS |
|----------|-----------|---------------:|---------------:|------------:|------------:|
| rows_100 | httpgres_native_v1 | 165 | 121 | 5777 | 7746 |
| batch_10 | httpgres_native_v1 | 401 | 338 | 2282 | 2729 |

### Phase 3 vs Phase 0 (Neon, c=1)

| Workload | Phase 0 p50 µs | Phase 3 p50 µs | Phase 0 QPS | Phase 3 QPS |
|----------|---------------:|---------------:|------------:|------------:|
| rows_100 | 130 | 122 | 6668 | 7762 |
| batch_10 | 371 | 360 | 2336 | 2506 |

### Phase 5 vs Phase 0 (Neon, c=1)

| Workload | Phase 0 p50 µs | Phase 5 p50 µs | Phase 0 QPS | Phase 5 QPS |
|----------|---------------:|---------------:|------------:|------------:|
| prep_cache_hit | 101 | 102 | 7957 | 8900 |
| prep_cache_miss | 120 | 125 | 7139 | 7330 |

`run-baseline.sh` no longer overwrites frozen Phase 0 baseline docs unless `HTTPGRES_PERF_WRITE_BASELINE=1`.
