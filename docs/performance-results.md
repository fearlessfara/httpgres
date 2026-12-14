# HTTPgres performance results

**Real measurements only — never fabricated.**

Phase 0 baseline (frozen; **not re-baselined** by gap-fill work): [`performance-baseline.md`](performance-baseline.md) / [`performance-baseline.json`](performance-baseline.json).

Machine-readable twin for the latest gap-fill extended matrix: [`performance-results.json`](performance-results.json). Raw companions: [`perf-runs/`](perf-runs/).

## Phase log

| Phase | Status | Notes |
|------:|--------|-------|
| 0 | recorded + gap-fill | Frozen Linux `quick-baseline` c≤64; macOS ARM64 **extended** suite c=1…256 incl. `rows_10000` / `batch_100` |
| 1 | landed | Single-pass Neon JSON + native envelope without row clone |
| 2 | landed | `query_raw` row stream → incremental encode; drain on size limit |
| 3 | landed | Borrowed text params; Neon path skips retaining structured row Values |
| 4 | landed (superseded) | Prior “skip ROLLBACK when clean” **reverted** in completion iteration — always ROLLBACK + light advisory unlock |
| 5 | landed | Per-connection LRU stmt cache (evict-one) + `result=evict` metric |
| 6 | landed | Batch prepare dedupe + **bounded pipelined prepare misses** (bound=8) |
| 7 | landed | Hot-path ints/floats via `itoa` + `serde_json::Number` |
| 8 | landed | WS/gateway + bridge `Bytes::copy_from_slice`; Criterion buffer-size benches |
| 9 | landed | SDK keep-alive + cold/warm benches (Rust/TS/Python) |
| 10 | landed | thin LTO kept; mimalloc/jemalloc/PGO evaluated — **not** defaulted |

## Gap-fill lab (macOS ARM64, Dec 2026 Europe/London)

| Item | Value |
|------|-------|
| Host | Darwin 27.2.0, Apple M3, 8 CPU, 16 GiB RAM |
| rustc | 1.100.1 |
| PostgreSQL | 16.16 (Docker `postgres:16`), loopback |
| Gateway | `target/release/httpgres`, `--trusted-local` |
| Suite | `extended`, iterations 40, concurrency **1,4,16,32,64,128,256** |
| Transports | `direct_postgres`, `httpgres_http1_neon`, `httpgres_native_v1` |
| PgBouncer | **skipped** (`HTTPGRES_BENCH_PGBOUNCER_PORT=0`) |
| Run dir | `/tmp/httpgres-perf/extended-gaps` → docs JSON + [`perf-runs/extended-gaps-table.md`](perf-runs/extended-gaps-table.md) |
| Result rows | **192** (3 skipped: batch on direct PG) |

Timezone: captured afternoon **14 Dec 2026 Europe/London** (UTC same day).

### Extended matrix headlines (measured)

| Transport | Workload | Conc | p50 µs | QPS | peak RSS kB |
|-----------|----------|-----:|-------:|----:|------------:|
| httpgres_http1_neon | select_1 | 1 | 153 | 6067.5 | 9600 |
| httpgres_http1_neon | select_1 | 128 | 833 | 20693.8 | 14832 |
| httpgres_http1_neon | select_1 | 256 | 910 | 18411.3 | 18816 |
| httpgres_native_v1 | select_1 | 1 | 144 | 6589.8 | 18864 |
| httpgres_http1_neon | rows_10000 | 1 | 1418 | 666.5 | 25968 |
| httpgres_http1_neon | batch_100 | 1 | 11727 | 81.1 | 98528 |
| httpgres_native_v1 | batch_100 | 1 | 10857 | 87.0 | 18176 |
| httpgres_http1_neon | batch_10 | 1 | 1193 | 809.5 | 97344 |

Full table: [`perf-runs/extended-gaps-table.md`](perf-runs/extended-gaps-table.md). Errors appear at high concurrency when pool/backend limits are hit (expected under `pool_saturation` / c≥64 on this lab).

### Core suite CPU / RSS sampling (same lab, c=1, 100 iters)

macOS `ps` CPU units are **centiseconds** (coarse on short windows). Absolute QPS on this interactive Mac run is lower than the extended matrix pass (thermal/load) — do not mix into Phase 0 Linux deltas.

| Transport | Workload | p50 µs | QPS | peak RSS kB | CPUΔ (cs) | CPU/req |
|-----------|----------|-------:|----:|------------:|----------:|--------:|
| httpgres_http1_neon | select_1 | 356 | 2705 | 13552 | 1 | 0.01 |
| httpgres_native_v1 | select_1 | 201 | 4843 | 13648 | 1 | 0.01 |
| httpgres_http1_neon | batch_10 | 1182 | 835 | 14032 | 1 | 0.01 |
| httpgres_native_v1 | batch_10 | 1188 | 829 | 14112 | 2 | 0.02 |

Source: [`perf-runs/core-gaps.json`](perf-runs/core-gaps.json).

### Criterion hot-path micros (Apple M3, `--quick`)

| Bench | time (approx) |
|-------|---------------|
| `ws_buffer_copy/bytes_copy/65536` | ~1.10 µs |
| `ws_buffer_copy/to_vec/65536` | ~1.12 µs |
| `json_int_encode/itoa_i64` | ~4.1 ns |
| `json_int_encode/format_i64` | ~34 ns |

Excerpt: [`perf-runs/criterion-hot-path.txt`](perf-runs/criterion-hot-path.txt). Flamegraphs / heaptrack / DHAT: **skipped** on this lab ([`perf-runs/alloc-profile.md`](perf-runs/alloc-profile.md)).

### Phase 9 — SDK cold vs warm

| SDK | Cold | Warm p50 | Notes |
|-----|------|----------|-------|
| rust_official_client | 12324 µs first query | 477 µs | qps≈1988 |
| typescript_fetch | 39.0 ms first / 1.46 ms cold p50 | 0.56 ms | 80 warm samples |
| python_urllib | 4.18 ms first / 0.71 ms cold p50 | 0.54 ms | reused opener |

Source: [`perf-runs/sdk-cold-warm.md`](perf-runs/sdk-cold-warm.md).

### Phase 10 — allocator / PGO decisions

Single-run Neon `select_1` c=1 A/B ([`perf-runs/allocator-compare.md`](perf-runs/allocator-compare.md)):

| Variant | p50 µs | QPS | peak RSS kB |
|---------|-------:|----:|------------:|
| default (system) | 250 | 2862.9 | 10880 |
| mimalloc | 229 | 3831.2 | 12320 |
| jemalloc | 212 | 4055.5 | 13488 |

**Decision:** keep the **system allocator** as default. Alternate allocators are optional features (`mimalloc` / `jemalloc`) for further labs; one noisy smoke is not a portable win (RSS rose; numbers vary heavily vs other runs on this host).

**PGO:** skipped — `llvm-profdata` / rustup `llvm-tools` not installed ([`perf-runs/pgo-eval.txt`](perf-runs/pgo-eval.txt)). Default release profile remains `lto=thin`, `codegen-units=1`, `opt-level=3`. No `target-cpu=native`.

## Cumulative vs Phase 0 (prior Linux lab, unchanged)

Earlier v0.6 merge (Linux cloud lab) still stands for Phase 0→final deltas. Headline Neon HTTP/1.1 c=1: `select_1` 88→71 µs / 6940→12701 QPS — see previous section in git history / PR #19. Gap-fill work above is a **different host**; do not compute “% vs Phase 0” by mixing macOS and Linux rows.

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
