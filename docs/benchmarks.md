# HTTPgres benchmarks

Reproducible latency and throughput measurements for HTTPgres transports versus
direct PostgreSQL and PgBouncer. **All numbers in this document and in
[`benchmarks-results.md`](benchmarks-results.md) / [`benchmarks-results.json`](benchmarks-results.json)
are from real local runs — never fabricated.**

Spec alignment: performance targets (§13) and comparison matrix (§14).

## How to reproduce

### Lab prerequisites

- PostgreSQL 16+ with the demo roles from `examples/docker-compose/init.sql`
- Optional PgBouncer on `127.0.0.1:6432` (**session** pooling when using
  `tokio-postgres` prepared statements; transaction pooling breaks cached
  prepares — see notes below)
- Rust stable (workspace `rust-toolchain.toml`)

```bash
# start Postgres, create roles, optionally start PgBouncer (session mode)
# then:
./tests/benchmarks/scripts/run-benchmarks.sh

# smoke (concurrency=1, 20 iterations) — also used in CI:
HTTPGRES_BENCH_SMOKE=1 ./tests/benchmarks/scripts/run-benchmarks.sh

# Criterion micro-smoke (stats helper only):
cargo bench -p httpgres-benchmarks --bench smoke
```

The harness binary is `httpgres-bench` (`tests/benchmarks`).

### What is measured

| Metric | Definition |
|--------|------------|
| Init | Client/connection construction time (transport-specific) |
| First query | First successful `SELECT 1` after init (cold path for that client) |
| Warm p50/p95/p99 | Percentiles of per-query wall time after one discarded warmup per worker |
| QPS | Completed warm queries ÷ wall-clock seconds for that run |
| Concurrency | Parallel workers: 1, 10, 100 (1 000 omitted — not reliable on this 4-vCPU lab) |

Workload (HTTP / native / official client / direct / PgBouncer):

```sql
SELECT 1::int AS n
```

Workload (WebSocket bridge): PostgreSQL **simple query** `SELECT 1` (see caveat).

## Transports

| Id | Path |
|----|------|
| `direct_postgres` | `tokio-postgres` → Postgres `:5432` |
| `pgbouncer` | `tokio-postgres` → PgBouncer `:6432` → Postgres |
| `httpgres_http1_neon` | reqwest HTTP/1.1 → `POST /sql` (Neon-compatible) |
| `httpgres_http2_neon` | reqwest HTTP/2 prior knowledge → `POST /sql` |
| `httpgres_native_v1` | reqwest HTTP/1.1 → `POST /v1/query` (Basic auth) |
| `httpgres_official_client` | `httpgres-client` crate → `POST /sql` |
| `httpgres_websocket_bridge` | `tokio-postgres` → local TCP bridge → WS `/v2` → Postgres |

## Latest lab results (summary)

**Host:** Linux 6.12, x86_64, 4 vCPU, 15 GiB RAM (Cursor Cloud agent VM)  
**Stack:** PostgreSQL 16.16, PgBouncer 1.22 (session pool, `server_tls_sslmode=disable`), HTTPgres release binary, cleartext loopback (no TLS)  
**Date:** 2026-12-12 (Europe/London)  
**Iterations:** 200 per worker  

Gateway RSS during the HTTP portion of the suite was about **17 MiB**; process CPU sampled around **70–73%** of one core under concurrent HTTP load.

### Warm latency / QPS (selected)

| Transport | Conc | p50 (µs) | p95 (µs) | p99 (µs) | QPS | Init (µs) | First (µs) |
|-----------|-----:|---------:|---------:|---------:|----:|----------:|-----------:|
| direct_postgres | 1 | 53 | 62 | 66 | 13319 | 3730 | 772 |
| direct_postgres | 10 | 142 | 264 | 925 | 42782 | 2748 | 335 |
| direct_postgres | 100 | 1511 | 2860 | 4844 | 48618 | 2829 | 331 |
| pgbouncer | 1 | 82 | 92 | 182 | 11313 | 822 | 234 |
| pgbouncer | 10 | 260 | 329 | 375 | 35991 | 180 | 267 |
| pgbouncer | 100 | 1226 | 1404 | 1805 | 39378 | 696 | 120 |
| httpgres_http1_neon | 1 | 3036 | 3479 | 3719 | 325 | ~0 | 4056 |
| httpgres_http1_neon | 10 | 10596 | 14832 | 16725 | 922 | ~0 | 2940 |
| httpgres_http1_neon | 100 | 117012 | 139717 | 150717 | 841 | ~0 | 3619 |
| httpgres_http2_neon | 1 | 3569 | 4585 | 5587 | 271 | ~0 | 45266 |
| httpgres_official_client | 1 | 3194 | 3682 | 3784 | 310 | 32 | 4207 |
| httpgres_native_v1 | 1 | 3455 | 4049 | 4214 | 285 | ~0 | 4011 |
| httpgres_websocket_bridge | 1 | 57 | 70 | 133 | 11463 | 4188 | 750 |
| httpgres_websocket_bridge | 10 | 189 | 466 | 1594 | 31891 | 4998 | 508 |
| httpgres_websocket_bridge | 100 | 2046 | 3493 | 4488 | 36629 | 5286 | 557 |

Full tables: [`benchmarks-results.md`](benchmarks-results.md). Machine JSON: [`benchmarks-results.json`](benchmarks-results.json).

### Reading the numbers

- **Gateway overhead (local, c=1):** HTTP warm p50 ≈ **3.0–3.5 ms** vs direct Postgres ≈ **50 µs**. Most of the gap is JSON serialize/deserialize + HTTP framing + pool acquire on a cold-ish loopback path, not Postgres itself.
- **WebSocket bridge (simple query)** is within ~1.1× of direct Postgres at c=1 (57 µs vs 53 µs) — the wire proxy adds little when messages are not stuck behind delayed ACKs.
- **HTTP/2** is measurable with prior knowledge; first-query latency includes an H2 preface/settings cost (~45 ms on this lab). Warm latency is similar to HTTP/1.1.
- **Official client** tracks Neon-compatible HTTP/1.1 closely (thin wrapper).
- **Concurrency 1000** was not run: 4 vCPUs + default Postgres `max_connections` make results noise-dominated.

## Method caveats (honest)

1. **Loopback only** — no WAN delay, TLS, or reverse proxy. Production HTTPS will add handshake and crypto cost.
2. **PgBouncer session mode** — required for `tokio-postgres` prepared-statement cache. Transaction pooling returns `prepared statement "sN" does not exist` under concurrency; that is expected PgBouncer behaviour, not an HTTPgres bug.
3. **WebSocket + extended query** — on this lab, tight `tokio-postgres` `query_one` loops through the bridge showed ~40 ms stalls consistent with delayed-ACK style gaps on `lo`, while `simple_query`, `psql`, and `asyncpg` stayed sub-millisecond. The suite therefore reports WS using the simple query protocol and treats the extended-query stall as an open follow-up (TCP_NODELAY is set on bridge/upstream sockets; dual-task copy is used in gateway + bridge).
4. **Memory / CPU** — sampled from `ps` on the gateway process during the suite; not a full profiler.
5. **Large result sets / auth-cache / WAN** — not included in this run; hooks exist to extend the harness.

## §13 target check

| Target | Observation on this lab |
|--------|-------------------------|
| Sub-ms gateway processing for simple queries under light load | **Not met for HTTP** (~3 ms warm p50). **Met for WS simple-query bridge** (tens of µs over direct). |
| One application-level HTTP round trip per stateless query | Yes (single `POST /sql` or `/v1/query`). |
| No upstream connect when pooled connection available | Warm HTTP queries reuse pools; first query pays connect/auth. |

## CI

- `ci.yml` → `perf-regression`: loose smoke floors (`tests/benchmarks/ci-thresholds.json`) + artifact upload.
- `perf-compare.yml`: manual / weekly / PRs labeled `perf-compare`. Runs a short suite (optional base-vs-head), writes compare JSON via `scripts/perf/compare-bench-results.py`, uploads `/tmp/perf-compare/` artifacts. Default warn-only on threshold breaches.

```bash
# Local compare of two harness JSON files:
python3 scripts/perf/compare-bench-results.py \
  --base /tmp/base.json --head /tmp/head.json \
  --json-out /tmp/compare.json --md-out /tmp/compare.md --warn-only

# Trigger meaningful CI compare:
gh workflow run perf-compare.yml
# or label a PR: perf-compare
```
