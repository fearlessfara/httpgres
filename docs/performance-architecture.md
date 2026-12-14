# HTTPgres performance architecture (v0.7)

Short map of the hot path after the v0.7 pooling/observability work. See also [`metrics.md`](metrics.md), [`pooling.md`](pooling.md), and [`observability.md`](observability.md).

## Request path

1. Axum receives body → parse JSON / Neon envelope  
2. API key + rate limit + auth concurrency gate  
3. Credential resolution → pool identity  
4. `PoolManager::acquire` (idle reuse preferred; fair waiters; optional admission limits)  
5. Prepare: LRU hit → Bind+Execute; miss → prepare (or optional typed oneshot)  
6. Stream rows → `RowEncodePlan` / `write_cell_direct` into bounded buffer  
7. Response headers (optional `Server-Timing`) → body  
8. Drop `PooledClient` → recycle (light: one exchange; full: ROLLBACK + DISCARD ALL)

## Timing attribution

`RequestTiming` aggregates monotonic stage durations. `gateway_processing_us` is an **approximation** (total minus attributed wait/DB/prepare/commit). Streaming encode may overlap DB wait — do not subtract independent histogram percentiles.

## Pool fairness

Waiters register `Notified` interest before the final idle re-check. Single returns use `notify_one` with cancel relay; eviction/failure paths still broadcast. See `crates/httpgres-pool/src/wait.rs`.

## Execution strategies

| Strategy | When |
|----------|------|
| `cached_prepared` | Statement LRU hit |
| `uncached_prepared` | Miss → prepare + cache insert |
| `typed_oneshot` | `HTTPGRES_TYPED_ONESHOT=true` miss → `query_typed_raw`, no cache insert |
| `batch_sequential` | Default batch depth 1 |
| `batch_pipelined` | `HTTPGRES_BATCH_EXEC_PIPELINE_DEPTH` &gt; 1 |

## What v0.7 deliberately did not do

- No query result caching  
- No version bump / publish  
- No new binary transport protocol  
- No default allocator / PGO change (reuses v0.6 evaluation)
