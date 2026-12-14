# Connection pooling

HTTPgres pools native PostgreSQL connections for the **HTTP** SQL path. WebSocket sessions pin one upstream connection per client session and do not share the HTTP pool.

## Identity isolation

Each pool key includes database name, username, and a digest derived from the password material. Connections authenticated as user A are never reused for user B — even if usernames collide across passwords after rotation.

Details: [ADR 0003](adr/0003-identity-isolated-pooling.md).

## Limits

| Variable | Default | Description |
|----------|---------|-------------|
| `HTTPGRES_MAX_CONNECTIONS` | `100` | Unified physical upstream budget (HTTP idle/active + WebSocket pins) |
| `HTTPGRES_MAX_CONNECTIONS_PER_POOL` | `8` | Per-identity pool size |
| `HTTPGRES_MAX_POOLS` | `64` | Max distinct identity pools |
| `HTTPGRES_ACQUIRE_TIMEOUT_MS` | `5000` | Wait for a free pooled connection |
| `HTTPGRES_CONNECT_TIMEOUT_MS` | `5000` | New upstream connect timeout |
| `HTTPGRES_IDLE_TIMEOUT_SECS` | `30` | Drop idle pooled connections |
| `HTTPGRES_MAX_LIFETIME_SECS` | `900` | Max lifetime before recycle |
| `HTTPGRES_IDLE_CLEANUP_INTERVAL_SECS` | `15` | Background cleanup + empty-pool eviction |
| `HTTPGRES_REVALIDATE_INTERVAL_SECS` | `300` | Credential revalidation interval (revocation) |
| `HTTPGRES_MAX_BATCH_QUERIES` | `100` | Max statements per HTTP batch |
| `HTTPGRES_TYPED_ONESHOT` | `false` | Experimental: uncached one-shots via `query_typed` (no cache insert) |
| `HTTPGRES_BATCH_EXEC_PIPELINE_DEPTH` | `1` | In-flight batch executes per connection (`1` = sequential; max 32) |
| `HTTPGRES_STATEMENT_TIMEOUT_MS` | `30000` | Session + gateway-enforced query deadline |
| `HTTPGRES_UPSTREAM_SSLMODE` | `disable` | `disable` / `require` / `verify-ca` / `verify-full` |
| `HTTPGRES_UPSTREAM_SSLROOTCERT` | — | PEM CA bundle for verify-ca / verify-full |

`HTTPGRES_MAX_CONNECTIONS` is a **physical** cap: idle pooled connections keep their budget permits for their full lifetime, and WebSocket sessions consume the same budget after StartupMessage (auth intent) is received.

## Hot-path recycling (v0.3)

On checkout return the gateway **always** issues `ROLLBACK` (never skipped based on SQL-keyword heuristics). Light recycle also runs `pg_advisory_unlock_all()` so session advisory locks taken via user functions cannot leak. A full `DISCARD ALL` (and timeout restore) runs when the request may have dirtied broader session state (`SET`, `LISTEN`, `CREATE TEMP`, `CALL`/`DO`, …). Clean SELECT/DML checkouts keep the per-connection prepared-statement cache so warm HTTP queries avoid a Parse round-trip.

## Request behaviour

- Single queries and atomic batches check out one connection, execute, then return it (after reset on error / batch rollback).
- Oversized bodies/responses are rejected (`HTTPGRES_MAX_REQUEST_BYTES` / `HTTPGRES_MAX_RESPONSE_BYTES`).
- Clients must **not** automatically retry a write after an ambiguous network failure.

## WebSocket / bridge

| Mode | Pooling |
|------|---------|
| HTTP `/sql`, `/v1/query` | Identity-isolated pools above |
| WebSocket `/v2`, `/ws` | One dedicated upstream TCP connection per session |
| `httpgres bridge` | Local TCP accept → WS session; limits via `HTTPGRES_BRIDGE_*` |

## Metrics

Prometheus `/metrics` exposes pool utilisation, acquire latency, active/idle connections, auth lockouts, and related counters. Avoid high-cardinality labels; passwords are never used as label values.
