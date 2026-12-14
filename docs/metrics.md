# Metrics reference

HTTPgres exposes Prometheus text metrics at `GET /metrics` (main listener, or a dedicated management listen address when configured). Histograms use latency buckets from ~1 µs to 30 s (see `crates/httpgres/src/metrics.rs`); byte histograms use separate size buckets.

Instrumentation lives in:

- Request path: `crates/httpgres/src/timing.rs`, `routes/sql.rs`, `routes/native.rs`
- Pool / execute: `crates/httpgres-pool/src/manager.rs`, `execute.rs`, `budget.rs`
- WebSocket / auth / limits: `ws.rs`, `auth_limit.rs`, `rate_limit.rs`, `security.rs`

## Cardinality rules

| Allowed | Avoid |
|---------|--------|
| Low-cardinality enums: `endpoint` (`sql`, `v1_query`), `result`, `mode`, `reason`, `scope`, `stage`, `source` | SQL text, usernames, passwords, digests, client IPs, database names as labels |
| Opaque numeric `pool_id` on `httpgres_idle_connections` only | High-cardinality per-request or per-query labels |
| Aggregate gauges (`httpgres_pool_*`) for dashboards | Expanding `pool_id` series in alerts without need |

Prefer **`httpgres_pool_active_connections` / `httpgres_pool_idle_connections` / `httpgres_pool_waiting_requests`** over summing per-`pool_id` idle gauges.

## PromQL notes

- Percentiles: `histogram_quantile(φ, sum by (le[, labels…]) (rate(<metric>_bucket[…])))`.
- **Do not subtract independently calculated percentiles** to estimate gateway overhead.
- **Do not sum overlapping stage percentiles.** Stages can overlap (especially encode vs stream).
- `httpgres_gateway_processing_duration_seconds` is an **approximation** recorded on the request path — use that series directly; do not derive it from other quantiles.

---

## Request / stage histograms

Unless noted, request-path histograms are recorded from `RequestTiming::record_histograms` with label `endpoint`. Values are only emitted when the stage duration is &gt; 0.

### `httpgres_request_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | Wall time of the HTTP SQL handler from start to completion (success or mapped error after acquire). |
| **Excludes** | Time after the handler returns; WebSocket session lifetime. |

### `httpgres_auth_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | Credential parse / auth gate work attributed via `record_auth` (API key / connection-string handling on the request path). |
| **Excludes** | Upstream Postgres password authentication during connect (see pool connect / auth failures). |

### `httpgres_pool_acquire_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | End-to-end time to obtain a pooled client for the request (idle reuse, wait, and/or new connect as needed). |
| **Excludes** | Query execution and response encoding after acquire succeeds. |

### `httpgres_pool_wait_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` on request-path copies; **no** `endpoint` on pool-internal wait samples |
| **Includes** | Time blocked waiting for an idle connection notification when no idle/new slot was immediately available. |
| **Excludes** | Successful instant acquires; TCP connect time (see connect histogram). |

Recorded both in the pool manager (per wait loop iteration) and optionally on the request timing object when wait is attributed there.

### `httpgres_pool_connect_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | none |
| **Includes** | Time to open a new upstream connection (success or failure path that still records elapsed). |
| **Excludes** | Waiting for a pool slot before connect starts. |

### `httpgres_statement_prepare_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` on request-path samples; **none** on pool prepare-on-miss samples |
| **Includes** | Prepare / parse work on statement cache miss. |
| **Excludes** | Cache hits (counted on `httpgres_stmt_cache_total{result="hit"}` only). |

### `httpgres_db_first_row_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | Time until the first result row is available (when measured). |
| **Excludes** | Remaining stream consumption after the first row. |

### `httpgres_db_stream_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` on request-path; **none** on execute-path samples |
| **Includes** | Time spent streaming / consuming query results from Postgres. |
| **Excludes** | Pure JSON encode after rows are buffered (see encode histogram); may still overlap encode when streaming into the encoder. |

### `httpgres_response_encode_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | Response body encoding attributed to the request. |
| **Excludes** | Network write time after the handler finishes (kernel / proxy). May overlap DB stream when encoding is interleaved. |

### `httpgres_gateway_processing_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | **Approximate** gateway-exclusive work: `total_request − (pool_acquire + db_stream + db_first_row + prepare + commit + rollback)` (see `finalize_gateway_estimate`). |
| **Excludes** | Nothing guaranteed — residual may include unattributed waits, overlap, and scheduling noise. |

**Important:** This is not a precise CPU timer. Overlap (e.g. encode vs stream) means the residual can under- or over-count. Never compute “gateway” by subtracting other panels’ p95/p99 values.

### `httpgres_transaction_commit_duration_seconds` / `httpgres_transaction_rollback_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `endpoint` |
| **Includes** | Commit or rollback work attributed on the request timing object when &gt; 0. |
| **Excludes** | Light/full **pool recycle** ROLLBACK/DISCARD (see recycle histogram). |

### `httpgres_connection_recycle_duration_seconds`

| | |
|--|--|
| **Type** | Histogram (seconds) |
| **Labels** | `mode` = `full` \| `light` |
| **Includes** | Recycle path from start of cleanup through successful session reset (`DISCARD ALL` + session SETs for full; batched `ROLLBACK` + advisory unlock for light). |
| **Excludes** | Failed recycle paths that drop the connection without recording a successful recycle sample. |

### `httpgres_response_bytes` / `httpgres_request_bytes`

| | |
|--|--|
| **Type** | Histogram (bytes) |
| **Labels** | `endpoint` |
| **Includes** | Response / request body sizes recorded on the timing object when &gt; 0. |
| **Buckets** | Separate from latency (`BYTES_BUCKETS` in `metrics.rs`). |

---

## Counters

### `httpgres_requests_total`

HTTP SQL requests. Labels: `endpoint` = `sql` \| `v1_query`.

### `httpgres_queries_total`

Upstream query executions (pool execute path). No labels.

### `httpgres_rows_returned_total`

Rows returned to the client. Labels: `endpoint`.

### `httpgres_errors_total`

Mapped HTTP SQL errors (Neon path increments today). No labels.

### `httpgres_pool_acquire_total`

Successful acquires. Labels: `result` = `reuse` \| `new`.

### `httpgres_pool_recycle_total`

Successful recycles. Labels: `mode` = `full` \| `light`.

### `httpgres_stmt_cache_total`

Statement cache events. Labels: `result` = `hit` \| `miss` \| `evict`.

### `httpgres_pool_evictions_total` / `httpgres_pool_auth_invalidations_total` / `httpgres_pool_rotation_invalidations_total`

Pool lifecycle counters (no labels).

### `httpgres_auth_failures_total`

Auth failures. Optional label `source` = `limiter` on limiter path; pool auth failures may omit `source`.

### `httpgres_auth_rejected_total`

Request rejected before query. Labels: `reason` = `lockout` \| `concurrency`.

### `httpgres_auth_lockouts_total`

Lockouts established. No labels.

### `httpgres_rate_limited_total`

Rate limit hits. Labels: `scope` = `global` \| `ip` \| `identity`.

### `httpgres_query_cancellations_total`

Query cancel. Labels: `reason` = `deadline` \| `client` \| `drop`. Use `deadline` as the closest “query timeout” signal.

### `httpgres_query_execution_strategy_total`

PostgreSQL execution strategy selected on the hot path. Labels: `strategy` =

| Value | Meaning |
|-------|---------|
| `cached_prepared` | Statement cache hit; Bind+Execute only |
| `uncached_prepared` | Cache miss; Parse/Describe then execute (default) |
| `typed_single_roundtrip` | Experimental `HTTPGRES_TYPED_ONESHOT`; `query_typed` Parse+Bind+Describe+Execute+Sync without cache insert |
| `batch_sequential` | Batch with `HTTPGRES_BATCH_EXEC_PIPELINE_DEPTH=1` (default) |
| `batch_pipelined` | Batch with pipeline depth &gt; 1 |

### `httpgres_batch_size` / `httpgres_batch_queries_total`

Batch request size histogram and per-query counter (recorded when a batch starts).

### `httpgres_idle_cleanup_total`

Idle pool cleanup removals. No labels.

### WebSocket counters

| Metric | Labels | Meaning |
|--------|--------|---------|
| `httpgres_ws_sessions_total` | — | Accepted sessions |
| `httpgres_ws_rejected_total` | `reason` = `origin` \| `limit` \| `budget` | Rejected upgrades |
| `httpgres_ws_errors_total` | `stage` = `startup` \| `resolve` \| `connect` \| `connect_timeout` \| `pipe` | Session errors |
| `httpgres_ws_idle_timeouts_total` | — | Idle timeouts |
| `httpgres_ws_address_param_ignored_total` | — | Neon `?address=` ignored for routing |

---

## Gauges

| Metric | Labels | Meaning |
|--------|--------|---------|
| `httpgres_pool_active_connections` | — | Aggregate checked-out pool clients |
| `httpgres_pool_idle_connections` | — | Aggregate idle clients (prefer this for dashboards) |
| `httpgres_pool_waiting_requests` | — | Requests waiting for idle notify |
| `httpgres_idle_connections` | `pool_id` | Per-identity-pool idle depth (opaque id; higher cardinality) |
| `httpgres_pools` | — | Number of identity pools |
| `httpgres_upstream_connections` | — | Held global connection-budget permits (≈ physical PG sockets) |
| `httpgres_websocket_sessions` | — | Active WS sessions |

### Not exported (yet)

These appear in the Phase 11 dashboard wishlist but have **no** series today:

- Connecting / recycling in-flight gauges
- Dedicated pool acquire-timeout counter (timeouts surface as request errors / client failures; waiters via `httpgres_pool_waiting_requests`)
- Process CPU / RSS (use node/cAdvisor exporters if needed)

---

## Related

- Operator guide: [observability.md](observability.md)
- Pooling behaviour: [pooling.md](pooling.md)
- Dashboards / Compose: [`deploy/observability/`](../deploy/observability/)
