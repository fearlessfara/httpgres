# HTTPgres

**Any PostgreSQL. Any runtime. One HTTPS endpoint.**

HTTPgres is a Rust PostgreSQL gateway that exposes SQL over HTTP and native PostgreSQL wire protocol over WebSockets for serverless and edge runtimes. It includes Neon HTTP/WS compatibility, identity-isolated pooling, atomic batch transactions, official HTTP drivers, an optional local TCP→WebSocket bridge, and production security hardening (TLS policy, auth abuse controls, observability hooks).

## Quick start

Five-minute path: [docs/quick-start.md](docs/quick-start.md).

### Prerequisites

- Rust 1.88+ (stable)
- PostgreSQL 14+ (local or Docker Compose)

### Docker Compose

```bash
docker compose up --build
# gateway: http://127.0.0.1:8080
# demo users: httpgres_a / password_a → db_a (see examples/docker-compose/init.sql)
```

Compose sets `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true`. Prefer TLS termination (Caddy, Traefik, nginx, Cloudflare Tunnel) in front for production — see [docs/tls.md](docs/tls.md) and [docs/deployment.md](docs/deployment.md).

### Run against local Postgres

```bash
# create demo users/dbs (example)
psql -U postgres -c "CREATE USER httpgres_a WITH PASSWORD 'password_a';"
psql -U postgres -c "CREATE DATABASE db_a OWNER httpgres_a;"

cargo run -p httpgres -- \
  --upstream-host 127.0.0.1 \
  --upstream-port 5432 \
  --listen-addr 127.0.0.1:8080
```

### Query with curl (Neon-compatible `/sql`)

```bash
curl -s http://127.0.0.1:8080/sql \
  -H 'content-type: application/json' \
  -H 'Neon-Connection-String: postgresql://httpgres_a:password_a@localhost/db_a' \
  -H 'Neon-Raw-Text-Output: true' \
  -H 'Neon-Array-Mode: true' \
  -d '{"query":"SELECT $1::int AS n","params":[42]}'
```

### Official drivers & Neon SDK

```js
import { httpgres } from '@httpgres/client';

const sql = httpgres('postgresql://httpgres_a:password_a@localhost/db_a', {
  endpoint: 'http://127.0.0.1:8080',
});
const rows = await sql`SELECT ${42}::int AS n`;
```

Neon HTTP/WS and bridge examples: [docs/neon-compatibility.md](docs/neon-compatibility.md), [docs/websocket.md](docs/websocket.md).

## Features

- Neon-compatible `POST /sql` (single query + atomic batches)
- Native `POST /v1/query`
- Official HTTP drivers: `@httpgres/client`, Rust `httpgres-client`, Python `httpgres`
- ORM: Drizzle (`integrations/drizzle`) and SQLAlchemy dialect `postgresql+httpgres://` (verified over HTTP)
- Stateful WebSocket wire proxy (`/v2`, `/ws`) with session pinning
- `httpgres bridge` local TCP→WS for unmodified drivers
- PostgreSQL username/password as source of truth (no credential registration)
- Multi-database / multi-user on one gateway
- Identity-isolated connection pools (HTTP path)
- SQLSTATE error propagation
- Timeouts, request/response size limits, WS session limits + idle cleanup
- `GET /health`, `/ready`, `/metrics`
- TLS enforcement + optional in-process rustls; proxy/Tunnel termination documented
- Auth rate limiting / brute-force lockout (never logs secrets)
- Optional OpenTelemetry OTLP hooks (Prometheus `/metrics` retained)
- Multi-arch Docker/Buildx + release artifact workflows (publish gated)
- Reproducible multi-transport benchmarks (`tests/benchmarks`)
- Apache-2.0 license

## Configuration

| Variable | Default | Description |
|----------|---------|-------------|
| `HTTPGRES_LISTEN_ADDR` | `0.0.0.0:8080` | Listen address |
| `HTTPGRES_UPSTREAM_HOST` | `127.0.0.1` | Allowlisted Postgres host |
| `HTTPGRES_UPSTREAM_PORT` | `5432` | Postgres port |
| `HTTPGRES_MAX_CONNECTIONS` | `100` | Unified physical upstream budget (HTTP + WS) |
| `HTTPGRES_MAX_CONNECTIONS_PER_POOL` | `8` | Per-identity pool size |
| `HTTPGRES_UPSTREAM_SSLMODE` | `disable` | Upstream TLS: disable / require / verify-ca / verify-full |
| `HTTPGRES_MAX_BATCH_QUERIES` | `100` | Max statements per HTTP batch |
| `HTTPGRES_MAX_POOLS` | `64` | Max identity pools |
| `HTTPGRES_STATEMENT_TIMEOUT_MS` | `30000` | Statement timeout |
| `HTTPGRES_ACQUIRE_TIMEOUT_MS` | `5000` | Pool acquire timeout |
| `HTTPGRES_CONNECT_TIMEOUT_MS` | `5000` | Connect timeout |
| `HTTPGRES_IDLE_TIMEOUT_SECS` | `30` | Pool idle connection timeout |
| `HTTPGRES_MAX_LIFETIME_SECS` | `900` | Max connection lifetime |
| `HTTPGRES_IDLE_CLEANUP_INTERVAL_SECS` | `15` | Background idle pool cleanup interval |
| `HTTPGRES_MAX_REQUEST_BYTES` | `1048576` | Request body limit |
| `HTTPGRES_MAX_RESPONSE_BYTES` | `4194304` | Response size limit |
| `HTTPGRES_MAX_WS_SESSIONS` | `128` | Max concurrent WebSocket sessions |
| `HTTPGRES_WS_IDLE_TIMEOUT_MS` | `300000` | Idle WS session timeout |
| `HTTPGRES_WS_MAX_MESSAGE_BYTES` | `16777216` | Max WS binary message size |
| `HTTPGRES_TLS_CERT` / `HTTPGRES_TLS_KEY` | _(unset)_ | In-process rustls cert/key paths |
| `HTTPGRES_TLS_TERMINATED_EXTERNALLY` | `false` | Allow plain HTTP behind a TLS proxy |
| `HTTPGRES_TRUSTED_LOCAL` | `false` | Allow plain HTTP on non-loopback binds (lab only) |
| `HTTPGRES_TRUST_FORWARDED_HEADERS` | `false` | Trust `X-Forwarded-For` / `X-Real-IP` for auth lockout |
| `HTTPGRES_AUTH_MAX_FAILURES` | `10` | Failures before lockout |
| `HTTPGRES_AUTH_FAILURE_WINDOW_SECS` | `60` | Failure counting window |
| `HTTPGRES_AUTH_LOCKOUT_SECS` | `60` | Lockout duration |
| `HTTPGRES_AUTH_TRACKER_MAX_KEYS` | `10000` | Max tracked (IP, user) keys |
| `HTTPGRES_OTEL_ENDPOINT` | _(unset)_ | Optional OTLP HTTP endpoint |
| `HTTPGRES_LOG_FORMAT` | `text` | `text` or `json` |

Bridge-specific: `HTTPGRES_BRIDGE_LISTEN`, `HTTPGRES_BRIDGE_ENDPOINT`, `HTTPGRES_BRIDGE_MAX_SESSIONS`, `HTTPGRES_BRIDGE_IDLE_TIMEOUT_MS`.

Auth & pooling deep-dives: [docs/authentication.md](docs/authentication.md), [docs/pooling.md](docs/pooling.md).

## Development

```bash
cargo test -p httpgres-protocol
cargo test -p httpgres --lib
cargo test -p httpgres-bridge --lib
cargo test -p httpgres-client -- --test-threads=1
cargo test -p httpgres-integration -- --test-threads=1

# Official TypeScript client (builds gateway binary first)
cargo build -p httpgres
cd drivers/typescript && npm install && npm test

# Official Python client
cd drivers/python && pip install -e ".[dev]" && pytest

# Drizzle ORM integration
cd integrations/drizzle && npm install && npm test

# SQLAlchemy dialect integration
cd drivers/python && pip install -e ".[orm,dev]"
cd ../.. && python -m pytest -q integrations/sqlalchemy

# Neon driver smoke test (HTTP + WebSocket; requires gateway + Postgres)
cd tests/neon-compat && npm install && npm run test:all

# App-emulation (§18): migrate/seed/query, txns, CRUD, auth isolation
cargo test -p httpgres-integration --test app_emulation -- --test-threads=1
cd tests/app-emulation && npm install && npm test
cd python && python -m pip install -e "../../../drivers/python[orm,dev]" && python -m pytest -q
```

Integration tests expect Postgres on `127.0.0.1:5432` with users from `examples/docker-compose/init.sql` (or set `HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`). See also [tests/app-emulation/README.md](tests/app-emulation/README.md).

> **Note:** Packages and container images are **not** published to npm/crates.io/PyPI/GHCR/Docker Hub until authorised. See [docs/distribution.md](docs/distribution.md).

## Documentation

| Topic | Doc |
|-------|-----|
| Five-minute quick start | [docs/quick-start.md](docs/quick-start.md) |
| Docker / Kubernetes / Tunnel | [docs/deployment.md](docs/deployment.md) |
| Authentication & connection strings | [docs/authentication.md](docs/authentication.md) |
| Connection pooling | [docs/pooling.md](docs/pooling.md) |
| HTTP SQL protocol | [docs/protocol.md](docs/protocol.md) |
| HTTP vs WebSocket | [docs/http-vs-websocket.md](docs/http-vs-websocket.md) |
| WebSocket + bridge | [docs/websocket.md](docs/websocket.md) |
| Neon compatibility | [docs/neon-compatibility.md](docs/neon-compatibility.md) |
| Official drivers | [docs/drivers.md](docs/drivers.md) |
| ORM compatibility matrix | [docs/orm-compatibility.md](docs/orm-compatibility.md) |
| TLS | [docs/tls.md](docs/tls.md) |
| Production security | [docs/security.md](docs/security.md) |
| Threat model | [docs/threat-model.md](docs/threat-model.md) |
| Known limitations | [docs/limitations.md](docs/limitations.md) |
| Troubleshooting | [docs/troubleshooting.md](docs/troubleshooting.md) |
| Contributing | [docs/contributing.md](docs/contributing.md) |
| Distribution (gated publish) | [docs/distribution.md](docs/distribution.md) |
| Benchmarks (method + results) | [docs/benchmarks.md](docs/benchmarks.md) |
| App-emulation tests | [tests/app-emulation/README.md](tests/app-emulation/README.md) |
| AWS Lambda example | [examples/aws-lambda/](examples/aws-lambda/) |
| Cloudflare Tunnel example | [examples/cloudflare-tunnel/](examples/cloudflare-tunnel/) |
| Kubernetes manifest | [deploy/kubernetes/httpgres.yaml](deploy/kubernetes/httpgres.yaml) |
| ADRs | [docs/adr/](docs/adr/) |

### Benchmarks

```bash
# Full lab suite (starts a release gateway unless one is already healthy):
./tests/benchmarks/scripts/run-benchmarks.sh

# CI-style smoke:
HTTPGRES_BENCH_SMOKE=1 ./tests/benchmarks/scripts/run-benchmarks.sh
```

## Not yet delivered

Prisma/Kysely verified suites, interactive ORM sessions beyond HTTP batches, mutual TLS / gateway bearer tokens, and published multi-arch images/packages remain open. See [docs/limitations.md](docs/limitations.md). **Do not publish packages until authorised.**

## License

Apache License 2.0 — see [LICENSE](LICENSE).
