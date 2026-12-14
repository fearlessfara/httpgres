# Known limitations

Status relative to the product acceptance criteria. Also see [milestone-1-gaps.md](milestone-1-gaps.md).

## Verified

- Multi-user / multi-database HTTP SQL against one allowlisted Postgres
- Neon HTTP + WS client compatibility harness
- Atomic HTTP batches; interactive sessions via WebSocket / TCP bridge
- Official TS / Rust / Python HTTP drivers (monorepo install)
- Drizzle + SQLAlchemy AUTOCOMMIT integration tests
- TLS policy, auth lockout, threat-model documentation
- Docker Compose AMD64 image build (multi-arch workflow prepared)
- App-emulation suites and reproducible benchmarks (`docs/benchmarks.md`)

## Partial

| Area | Limitation |
|------|------------|
| ORM interactive transactions | Use WS/bridge; HTTP drivers only do atomic batches |
| Alembic | Discrete AUTOCOMMIT DDL possible; transactional migrations prefer bridge/direct PG |
| Kysely | Plausible Neon-HTTP path; not integration-tested |
| Auth lockout | Per-process only |
| Large HTTP results | Full-buffer responses capped by `HTTPGRES_MAX_RESPONSE_BYTES` |
| PG cancel on HTTP | Gateway issues CancelRequest on deadline / handler drop; WS cancel remains native CancelRequest |

## Unsupported / not delivered

| Area | Notes |
|------|-------|
| Prisma | Not wired or verified |
| Neon `subtls` | Out of scope |
| Upstream Postgres TLS | Supported via `HTTPGRES_UPSTREAM_SSLMODE`; default remains `disable` for local Compose |
| mTLS / gateway bearer tokens | Not implemented |
| Multi-backend allowlist routing | Single upstream host/port |
| Published packages / images | Public cuts `v0.4.0` / `v0.5.0` / `v0.6.0` / `v0.7.0` (GitHub Release + registries via release-sdks) |
| Fuzzing harness in CI | Not yet wired |

## Semantic versioning

Current version is `0.7.0` (pre-1.0). Breaking protocol or driver changes may occur until 1.0. Follow GitHub Releases from tags.
