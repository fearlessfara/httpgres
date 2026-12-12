# Milestone gaps vs full acceptance criteria

## Delivered (milestones 1 + WebSocket/bridge)

- Neon HTTP `/sql` compatibility validated with `@neondatabase/serverless`
- Identity-isolated pooling + multi-user/multi-db
- Atomic batch transactions
- Native `/v1/query`, `/health`, `/ready`, `/metrics`
- Stateful WebSocket PostgreSQL wire proxy (`/v2`, `/ws`) with session pinning
- Neon WS negotiation compatibility (`wsProxy` / `/v2`, `?address=` ignored)
- Universal local TCP→WS bridge (`httpgres bridge`)
- Docker Compose + Apache-2.0 + protocol docs/ADRs
- Integration tests against real Postgres (HTTP + WS/bridge)

## Not yet delivered (planned next phases)

| Gap | Blocker / note | Best alternative now |
|-----|----------------|----------------------|
| In-process TLS (HTTPS / WSS) | Deferred; reverse-proxy TLS is the documented path | Terminate TLS at Caddy/Traefik/nginx/Cloudflare Tunnel |
| Official HTTP drivers (`@httpgres/client`, `httpgres-client`, Python `httpgres`) | **Delivered** in drivers PR (HTTP mode only; not published) | — |
| ORM integration suites (Drizzle, SQLAlchemy, …) | **HTTP verified**: Drizzle + SQLAlchemy AUTOCOMMIT (see `docs/orm-compatibility.md`). Interactive sessions / Prisma / Kysely still open | Use HTTP batches; WS/bridge for session ORMs |
| Neon experimental `subtls` Postgres-SSL-over-WS | Out of scope | `forceDisablePgSSL=true` + reverse-proxy `wss` |
| testcontainers-based CI on all runners | Docker unavailable in some agent environments | Local Postgres + Compose service containers in GitHub Actions |
| Multi-arch published images / crates.io / npm | Explicitly not publishing yet | Build from source / Compose |
| Auth rate limiting, mTLS, gateway bearer tokens | Hardening phase | Network controls + Postgres passwords |
| OpenTelemetry export | Prometheus only for now | Scrape `/metrics` |
| Streaming large result sets (HTTP) | Bounded full-buffer responses | Keep result sets under `HTTPGRES_MAX_RESPONSE_BYTES` |
| Optional multi-backend allowlisted routing | Single upstream host/port today | Run one gateway per Postgres |

## Environment note

When Docker is unavailable, integration tests use a host PostgreSQL instance (`HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`). GitHub Actions CI uses the Postgres service container.
