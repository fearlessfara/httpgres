# HTTP vs WebSocket compatibility

HTTPgres exposes two complementary transports. Milestone 1 + official HTTP drivers implement **stateless HTTPS only**. WebSocket wire mode and the TCP bridge are planned separately.

## What HTTP mode supports

| Capability | HTTP (`POST /sql`, `/v1/query`) | Official HTTP drivers |
|------------|----------------------------------|------------------------|
| Parameterised SQL | Yes | Yes |
| Single round-trip queries | Yes | Yes |
| Atomic batch transactions | Yes | Yes (`transaction` / `batch` / `execute_batch`) |
| Isolation / read-only / deferrable batches | Yes | Yes |
| SQLSTATE + structured errors | Yes | Yes |
| Abort / client timeout | Per-request | `AbortSignal` / reqwest timeout / httpx timeout |
| Multi-user / multi-db via PG credentials | Yes | Yes |
| Neon `@neondatabase/serverless` HTTP | Yes | Compatible transport |

## What HTTP mode does **not** support

| Capability | Status |
|------------|--------|
| Interactive `BEGIN` / `COMMIT` / `ROLLBACK` sessions | Requires WebSocket |
| Savepoints | Requires WebSocket |
| Server-side cursors | Requires WebSocket |
| Session GUCs / `SET` lasting across requests | Requires WebSocket |
| Temporary tables across requests | Requires WebSocket |
| Prepared statements reused across requests | Requires WebSocket |
| `LISTEN` / `NOTIFY` | Requires WebSocket |
| `COPY` | Requires WebSocket |
| PostgreSQL cancellation protocol | Partial — HTTP can abort the client request; full PG cancel is WebSocket-era |
| Drop-in replacement for `psycopg`/`pg` session semantics | Use future bridge |

## Driver packaging notes

| Package | Path | Transport |
|---------|------|-----------|
| `@httpgres/client` | `drivers/typescript` | Neon-compatible `POST /sql` via Fetch |
| `httpgres-client` (Rust) | `crates/client` | Neon-compatible `POST /sql` via reqwest |
| `httpgres` (Python) | `drivers/python` | Neon-compatible `POST /sql` via httpx |

The Rust **server** crate remains named `httpgres`; the Rust **client** crate is `httpgres-client` to avoid a Cargo workspace name clash. Python and npm package names follow the product spec (`httpgres`, `@httpgres/client`).

## ORM expectations

- **HTTP-friendly**: serverless ORMs / query builders that issue discrete statements or atomic batches (e.g. Drizzle via Neon HTTP adapter patterns).
- **Needs WebSocket or bridge**: libraries that open a long-lived PG session (`node-postgres` Client transaction lifecycle, full SQLAlchemy session patterns relying on connection state, JDBC session features, etc.).

Do not claim full ORM compatibility until integration tests pass against the appropriate transport.
