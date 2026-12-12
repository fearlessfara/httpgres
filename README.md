# HTTPgres

**Any PostgreSQL. Any runtime. One HTTPS endpoint.**

HTTPgres is a Rust PostgreSQL gateway that exposes SQL over HTTP for serverless and edge runtimes. Milestone 1 delivers Neon HTTP compatibility, identity-isolated pooling, and atomic batch transactions against unmodified PostgreSQL.

## Quick start

### Prerequisites

- Rust 1.88+ (stable)
- PostgreSQL 14+ (local or Docker Compose)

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

### Query with `@neondatabase/serverless`

```js
import { neon, neonConfig } from '@neondatabase/serverless';

neonConfig.fetchEndpoint = 'http://127.0.0.1:8080/sql';
// Node / undici: allow HTTP cleartext if needed for local dev

const sql = neon('postgresql://httpgres_a:password_a@localhost/db_a');
const rows = await sql`SELECT ${42}::int AS n`;
console.log(rows);
```

### Docker Compose

```bash
docker compose up --build
# gateway: http://127.0.0.1:8080
# demo users: httpgres_a / password_a → db_a (see examples/docker-compose/init.sql)
```

Place TLS termination (Caddy, Traefik, nginx, Cloudflare Tunnel) in front for production. The process listens on plain HTTP in this milestone.

## Features (milestone 1)

- Neon-compatible `POST /sql` (single query + atomic batches)
- Native `POST /v1/query`
- PostgreSQL username/password as source of truth (no credential registration)
- Multi-database / multi-user on one gateway
- Identity-isolated connection pools (wrong password never hits another identity’s pool)
- SQLSTATE error propagation
- Timeouts and request/response size limits
- `GET /health`, `/ready`, `/metrics`
- Apache-2.0 license

## Configuration

| Variable | Default | Description |
|----------|---------|-------------|
| `HTTPGRES_LISTEN_ADDR` | `0.0.0.0:8080` | Listen address |
| `HTTPGRES_UPSTREAM_HOST` | `127.0.0.1` | Allowlisted Postgres host |
| `HTTPGRES_UPSTREAM_PORT` | `5432` | Postgres port |
| `HTTPGRES_MAX_CONNECTIONS` | `100` | Global connection cap |
| `HTTPGRES_MAX_CONNECTIONS_PER_POOL` | `8` | Per-identity pool size |
| `HTTPGRES_MAX_POOLS` | `64` | Max identity pools |
| `HTTPGRES_STATEMENT_TIMEOUT_MS` | `30000` | Statement timeout |
| `HTTPGRES_ACQUIRE_TIMEOUT_MS` | `5000` | Pool acquire timeout |
| `HTTPGRES_CONNECT_TIMEOUT_MS` | `5000` | Connect timeout |
| `HTTPGRES_MAX_REQUEST_BYTES` | `10485760` | Request body limit |
| `HTTPGRES_MAX_RESPONSE_BYTES` | `10485760` | Response size limit |
| `HTTPGRES_LOG_FORMAT` | `text` | `text` or `json` |

## Development

```bash
cargo test -p httpgres-protocol
cargo test -p httpgres-integration -- --test-threads=1

# Neon driver smoke test (requires gateway + Postgres)
cd tests/neon-compat && npm install && npm test
```

Integration tests expect Postgres on `127.0.0.1:5432` with users from `examples/docker-compose/init.sql` (or set `HTTPGRES_TEST_PG_HOST` / `HTTPGRES_TEST_PG_PORT`).

> **Note:** This environment may not include Docker. Tests use a real Postgres instance (testcontainers/compose when Docker is available; local Postgres otherwise).

## Documentation

- [HTTP SQL protocol](docs/protocol.md)
- [ADR 0001 — Rust stack](docs/adr/0001-rust-stack.md)
- [ADR 0002 — Neon HTTP compatibility](docs/adr/0002-neon-http-compatibility.md)
- [ADR 0003 — Identity-isolated pooling](docs/adr/0003-identity-isolated-pooling.md)

## Not in this milestone

Official TS/Rust/Python clients, WebSocket wire proxy, TCP bridge, ORM integration suites, multi-arch release publishing, and full security hardening are planned next. See the product acceptance criteria for the full roadmap.

## License

Apache License 2.0 — see [LICENSE](LICENSE).
