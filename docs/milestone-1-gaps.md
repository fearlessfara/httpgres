# Milestone gaps vs full acceptance criteria

## Delivered (HTTP + WebSocket/bridge + drivers/ORMs + security)

- Neon HTTP `/sql` compatibility validated with `@neondatabase/serverless`
- Identity-isolated pooling + multi-user/multi-db
- Atomic batch transactions
- Native `/v1/query`, `/health`, `/ready`, `/metrics`
- Stateful WebSocket PostgreSQL wire proxy (`/v2`, `/ws`) with session pinning
- Neon WS negotiation compatibility (`wsProxy` / `/v2`, `?address=` ignored)
- Universal local TCP→WS bridge (`httpgres bridge`)
- Official HTTP drivers (`@httpgres/client`, `httpgres-client`, Python `httpgres`) — not published
- Verified ORM integrations: Drizzle + SQLAlchemy AUTOCOMMIT (see `docs/orm-compatibility.md`)
- Docker Compose + Apache-2.0 + protocol docs/ADRs
- Integration tests against real Postgres (HTTP + WS/bridge)
- TLS policy (in-process rustls, external termination, trusted local enforcement)
- Auth abuse controls (rate limit / lockout), tightened size/timeouts, idle cleanup
- Threat model + TLS docs; OpenTelemetry hooks (optional OTLP)

## Not yet delivered (planned next phases)

| Gap | Blocker / note | Best alternative now |
|-----|----------------|----------------------|
| ORM interactive sessions / Prisma / Kysely | HTTP batches verified; interactive needs WS/bridge soak; Prisma unsupported | Use HTTP batches; WS/bridge for session ORMs |
| Neon experimental `subtls` Postgres-SSL-over-WS | Out of scope | `forceDisablePgSSL=true` + reverse-proxy `wss` |
| testcontainers-based CI on all runners | Docker unavailable in some agent environments | Local Postgres + Compose service containers in GitHub Actions |
| Multi-arch published images / crates.io / npm | Explicitly not publishing yet | Build from source / Compose |
| Mutual TLS / gateway bearer tokens | Hardening follow-up | Network controls + Postgres passwords + auth lockout |
| Upstream Postgres TLS (`sslmode`) | Private-network assumption today | VPC / Compose network; enable PG TLS later |
| Streaming large result sets (HTTP) | Bounded full-buffer responses | Keep result sets under `HTTPGRES_MAX_RESPONSE_BYTES` |
| Optional multi-backend allowlisted routing | Single upstream host/port today | Run one gateway per Postgres |
| Shared auth lockout across replicas | In-process limiter | Edge rate limits at proxy / Tunnel |

## Environment note

When Docker is unavailable, integration tests use a host PostgreSQL instance (`HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`). GitHub Actions CI uses the Postgres service container.
