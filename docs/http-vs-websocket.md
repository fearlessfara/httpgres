# HTTP vs WebSocket compatibility

HTTPgres exposes two complementary transports: **stateless HTTPS** (primary serverless path) and **stateful WebSocket** wire proxy (interactive sessions). A local TCP→WS **bridge** lets unmodified `libpq` clients use the WebSocket path.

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
| Interactive `BEGIN` / `COMMIT` / `ROLLBACK` sessions | Use WebSocket `/v2` or `httpgres bridge` |
| Savepoints | WebSocket / bridge |
| Server-side cursors | WebSocket / bridge |
| Session GUCs / `SET` lasting across requests | WebSocket / bridge |
| Temporary tables across requests | WebSocket / bridge |
| Prepared statements reused across requests | WebSocket / bridge |
| `LISTEN` / `NOTIFY` | WebSocket / bridge |
| `COPY` | WebSocket / bridge |
| PostgreSQL cancellation protocol | Partial on HTTP (client abort); full cancel via WS/native |
| Drop-in replacement for `psycopg`/`pg` session semantics | Use `httpgres bridge` |

## Driver packaging notes

| Package | Path | Transport |
|---------|------|-----------|
| `@httpgres/client` | `drivers/typescript` | Neon-compatible `POST /sql` via Fetch |
| `httpgres-client` (Rust) | `crates/client` | Neon-compatible `POST /sql` via reqwest |
| `httpgres` (Python) | `drivers/python` | Neon-compatible `POST /sql` via httpx |

The Rust **server** crate remains named `httpgres`; the Rust **client** crate is `httpgres-client` to avoid a Cargo workspace name clash. Python and npm package names follow the product spec (`httpgres`, `@httpgres/client`).

## ORM expectations

See **[orm-compatibility.md](./orm-compatibility.md)** for the verified / partial / unsupported matrix.

| ORM | HTTP status | Package / path |
|-----|-------------|----------------|
| Drizzle | **Verified** (CRUD + `db.batch`) | `integrations/drizzle` |
| SQLAlchemy | **Verified** (AUTOCOMMIT Core + ORM + relationships) | `postgresql+httpgres://` / `integrations/sqlalchemy` |
| Prisma | **Unsupported** (unverified) | — |
| Kysely | **Partial** (untested Neon-HTTP-style path) | — |

- **HTTP-friendly**: serverless ORMs / query builders that issue discrete statements or atomic batches (Drizzle via neon-http + `@httpgres/client`).
- **Needs WebSocket or bridge**: interactive sessions (`db.transaction` callbacks, SQLAlchemy non-AUTOCOMMIT sessions, TypeORM, JDBC). Use `/v2` WS or `httpgres bridge`.

Do not claim full ORM compatibility until integration tests pass against the appropriate transport.
