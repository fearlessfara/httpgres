# ORM / query-builder compatibility

Status values: **verified** (integration tests against real Postgres + HTTPgres), **partial** (technically plausible / documented path, not fully tested), **unsupported** (blocked on missing transport or adapter work).

WebSocket wire proxy + TCP bridge live on draft PR #2 (`cursor/httpgres-websocket-bridge-8580`). That branch is **not** cleanly mergeable onto the HTTP drivers branch (CI + `Cargo.lock` conflicts); interactive session ORM work should land after PR #2 merges, or via a dedicated follow-up that resolves those conflicts.

## Matrix

| Library | HTTP (`POST /sql`) | WebSocket / bridge | Notes |
|---------|--------------------|--------------------|-------|
| **Drizzle ORM** | **Verified** (`integrations/drizzle`) | Partial (expected via WS + `node-postgres` / neon WS later) | Uses `@httpgres/client` through Drizzle `neon-http`. CRUD + `db.batch` verified. Interactive `db.transaction` unsupported on HTTP. |
| **SQLAlchemy** | **Verified** (AUTOCOMMIT Core + ORM) | Partial (full sessions need bridge) | Dialect `postgresql+httpgres://` in `httpgres.sqlalchemy`. Relationships via discrete SELECTs verified. Atomic interactive txns / savepoints unsupported on HTTP. |
| **Alembic** | **Partial** | Partial (preferred for transactional DDL) | Discrete DDL over HTTP with AUTOCOMMIT works in principle; transactional migration batches need WS/bridge or direct Postgres. See `integrations/sqlalchemy/README.md`. |
| **Prisma** | **Unsupported** (not verified) | Unsupported (not verified) | Prisma driver adapters (`@prisma/adapter-neon`, pg adapter) are not wired or tested against HTTPgres. Neon’s adapter talks to `@neondatabase/serverless`; pointing that client at our `/sql` *might* work for HTTP queries but is **unverified**. Do not claim Prisma support yet. |
| **Kysely** | **Partial** | Unsupported (not verified) | No first-party dialect in-repo. Kysely + Neon HTTP helpers are conceptually similar to Drizzle’s neon-http path; **not** integration-tested here. |
| **TypeORM** | Unsupported | Partial (via bridge once available) | Session-oriented; needs WS/bridge for honest support. |
| **Neon `@neondatabase/serverless` HTTP** | **Verified** (`tests/neon-compat`) | Verified on PR #2 branch | First-class gateway requirement. |

## HTTP what works

- Parameterised single statements
- Atomic multi-statement **batches** (`transaction` / `execute_batch` / Drizzle `db.batch`)
- ORM patterns that issue independent statements (CRUD, lazy relationship loads)

## HTTP what does not

- Interactive `BEGIN` / `COMMIT` / `ROLLBACK` sessions
- Savepoints, session GUCs, temp tables across requests, server-side cursors
- Drop-in replacement for `psycopg` / `pg` session semantics (use bridge when available)

## Package map

| Path | Role |
|------|------|
| `drivers/typescript` | `@httpgres/client` |
| `drivers/python` | `httpgres` + SQLAlchemy dialect entry points |
| `integrations/drizzle` | Drizzle helper + tests |
| `integrations/sqlalchemy` | SQLAlchemy/Alembic notes + tests |
| `docs/http-vs-websocket.md` | Transport capability matrix |
