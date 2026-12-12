# Milestone gaps vs full acceptance criteria

## Delivered

- Neon HTTP `/sql` compatibility validated with `@neondatabase/serverless`
- Identity-isolated pooling + multi-user/multi-db
- Atomic batch transactions
- Native `/v1/query`, `/health`, `/ready`, `/metrics`
- Stateful WebSocket PostgreSQL wire proxy (`/v2`, `/ws`) with session pinning
- Neon WS negotiation compatibility (`wsProxy` / `/v2`, `?address=` ignored)
- Universal local TCP→WS bridge (`httpgres bridge`)
- Official HTTP drivers (`@httpgres/client`, `httpgres-client`, Python `httpgres`) — metadata ready, not published
- Verified ORM integrations: Drizzle + SQLAlchemy AUTOCOMMIT (see `docs/orm-compatibility.md`)
- App-emulation integration suites (`tests/app-emulation`, `tests/integration` app_emulation)
- Reproducible multi-transport benchmarks (`tests/benchmarks`, `docs/benchmarks.md`)
- Docker Compose + multi-arch Dockerfile/Buildx workflow (push gated)
- Release workflow: binaries, SBOM, package dry-runs, draft GitHub Releases
- Security workflow: cargo-audit, npm audit, Trivy fs/image
- Ops docs: quick start, deployment (Docker/K8s/Tunnel), auth, pooling, drivers, Neon, security, limitations, troubleshooting, contributing, distribution
- TLS policy, auth abuse controls, threat model, OpenTelemetry hooks
- Integration tests against real Postgres (HTTP + WS/bridge)
- Apache-2.0 licence

## Not yet delivered (acceptance leftovers)

| Gap | Blocker / note | Best alternative now |
|-----|----------------|----------------------|
| ORM interactive sessions / Prisma / Kysely | HTTP batches verified; interactive needs WS/bridge soak; Prisma unsupported | Use HTTP batches; WS/bridge for session ORMs |
| Neon experimental `subtls` Postgres-SSL-over-WS | Out of scope | `forceDisablePgSSL=true` + reverse-proxy `wss` |
| testcontainers-based CI on all runners | Docker unavailable in some agent environments | Local Postgres + Compose service containers in GitHub Actions |
| Published multi-arch images / crates.io / npm / PyPI | Explicitly not publishing until authorised | Workflows + metadata prepared; build from source / Compose |
| Mutual TLS / gateway bearer tokens | Hardening follow-up | Network controls + Postgres passwords + auth lockout |
| Upstream Postgres TLS (`sslmode`) | Private-network assumption today | VPC / Compose network; enable PG TLS later |
| Streaming large result sets (HTTP) | Bounded full-buffer responses | Keep result sets under `HTTPGRES_MAX_RESPONSE_BYTES` |
| Optional multi-backend allowlisted routing | Single upstream host/port today | Run one gateway per Postgres |
| Shared auth lockout across replicas | In-process limiter | Edge rate limits at proxy / Tunnel |
| Fuzz testing in CI | Acceptance leftover | Parser unit/integration coverage today |

## Environment note

When Docker is unavailable, integration tests use a host PostgreSQL instance (`HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`). GitHub Actions CI uses the Postgres service container.
