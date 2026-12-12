# Milestone 1 — known gaps vs full acceptance criteria

Delivered in this milestone:

- Neon HTTP `/sql` compatibility validated with `@neondatabase/serverless`
- Identity-isolated pooling + multi-user/multi-db
- Atomic batch transactions
- Native `/v1/query`, `/health`, `/ready`, `/metrics`
- Docker Compose + Apache-2.0 + protocol docs/ADRs
- Integration tests against real Postgres

Not yet delivered (planned next phases):

| Gap | Blocker / note | Best alternative now |
|-----|----------------|----------------------|
| In-process TLS (HTTPS) | Deferred; reverse-proxy TLS is the documented path | Terminate TLS at Caddy/Traefik/nginx/Cloudflare Tunnel |
| WebSocket PostgreSQL wire protocol | Out of milestone scope | Use Neon HTTP or native `/v1/query` |
| Universal TCP bridge | Depends on WebSocket mode | Direct Postgres or HTTP clients |
| Official `@httpgres/client`, Rust `httpgres` client, Python driver | After HTTP surface stabilises | Use `@neondatabase/serverless` against HTTPgres |
| ORM integration suites (Drizzle, SQLAlchemy, …) | Needs official clients / WS | Neon HTTP driver for JS ORMs that support it |
| testcontainers-based CI on all runners | Docker unavailable in some agent environments | Local Postgres + Compose service containers in GitHub Actions |
| Multi-arch published images / crates.io / npm | Explicitly not publishing yet | Build from source / Compose |
| Auth rate limiting, mTLS, gateway bearer tokens | Hardening phase | Network controls + Postgres passwords |
| OpenTelemetry export | Prometheus only for now | Scrape `/metrics` |
| Streaming large result sets | Bounded full-buffer responses | Keep result sets under `HTTPGRES_MAX_RESPONSE_BYTES` |
| Optional multi-backend allowlisted routing | Single upstream host/port today | Run one gateway per Postgres |

## Environment note

When Docker is unavailable, integration tests use a host PostgreSQL instance (`HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`). GitHub Actions CI uses the Postgres service container.
