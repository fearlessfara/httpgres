# Authentication and connection strings

PostgreSQL username/password remain the source of truth. HTTPgres does not register users and does not replace Postgres RBAC / RLS.

## Credential sources

| Surface | How credentials are supplied |
|---------|------------------------------|
| Neon `POST /sql` | `Neon-Connection-String: postgresql://user:pass@host/db` |
| Native `POST /v1/query` | HTTP Basic auth + database selection header (see [protocol.md](protocol.md)) |
| Official HTTP drivers | Connection URI + `endpoint` pointing at the gateway |
| WebSocket `/v2` | Startup message carries user/database/password (wire protocol) |
| TCP bridge | Standard libpq URI to the local bridge port |

The **host and port inside client connection strings are ignored for routing**. Upstream is always the allowlisted `HTTPGRES_UPSTREAM_HOST` / `HTTPGRES_UPSTREAM_PORT` (SSRF protection).

## Connection string shape

```text
postgresql://USER:PASSWORD@ANY_HOST:ANY_PORT/DATABASE
```

| Component | Used by gateway? |
|-----------|------------------|
| User | Yes |
| Password | Yes (authenticated against Postgres; pool key includes identity digest) |
| Database | Yes |
| Host / port | Ignored for routing |
| Query params (`sslmode`, etc.) | Ignored for routing; gateway upstream TLS is `HTTPGRES_UPSTREAM_SSLMODE` |

Drivers also need the **gateway endpoint** separately, for example:

```text
endpoint=https://db.example.com
```

SQLAlchemy URI form:

```text
postgresql+httpgres://USER:PASSWORD@ignored/db?endpoint=https://db.example.com
```

## Auth abuse controls

Failed authentications are tracked per `(client IP, username)`:

| Variable | Default | Meaning |
|----------|---------|---------|
| `HTTPGRES_AUTH_MAX_FAILURES` | `10` | Failures before lockout |
| `HTTPGRES_AUTH_FAILURE_WINDOW_SECS` | `60` | Counting window |
| `HTTPGRES_AUTH_LOCKOUT_SECS` | `60` | Lockout duration |
| `HTTPGRES_AUTH_TRACKER_MAX_KEYS` | `10000` | Bound memory |
| `HTTPGRES_TRUST_FORWARDED_HEADERS` | `false` | Honour `X-Forwarded-For` / `X-Real-IP` |
| `HTTPGRES_TRUSTED_PROXY_CIDRS` | empty | When set, only these peer CIDRs may supply forwarded client IPs |
| `HTTPGRES_RATE_LIMIT_GLOBAL_RPS` | `0` (off) | Process-wide request limit per window |
| `HTTPGRES_RATE_LIMIT_PER_IP_RPS` | `0` (off) | Per-client-IP request limit |
| `HTTPGRES_RATE_LIMIT_PER_IDENTITY_RPS` | `0` (off) | Per-Postgres-username request limit |
| `HTTPGRES_RATE_LIMIT_WINDOW_MS` | `1000` | Rate-limit window |
| `HTTPGRES_AUTH_MAX_CONCURRENT` | `32` | Cap concurrent Postgres auth / first-connect attempts |
| `HTTPGRES_API_KEYS` | empty | Optional `key:scope,scope;…` perimeter keys (`sql`/`metrics`/`ws`/`admin`) |
| `HTTPGRES_WS_ALLOWED_ORIGINS` | empty | WebSocket `Origin` allowlist (`*` or `https://…`) |
| `HTTPGRES_CREDENTIAL_PEPPER` | unset | Keys credential identity digests used for pool partitioning |
| `HTTPGRES_MGMT_LISTEN_ADDR` | unset | Separate listener for `/metrics` (removed from the main port when set) |
| `HTTPGRES_AUDIT_LOG` | `true` | Structured audit events without SQL params / secrets |

Locked-out or rate-limited clients receive HTTP `429` with `Retry-After`. Passwords and full connection strings are never logged. Password buffers are zeroized on drop.

Lockout / rate-limit state is **in-process** (not shared across replicas). Combine with edge rate limits when running multiple pods.

### Optional gateway API keys

When `HTTPGRES_API_KEYS` is set, SQL and WebSocket upgrades require a matching key via `Authorization: Bearer <key>` or `X-Api-Key`. Postgres passwords remain mandatory for data access. For native `/v1/query`, if the API key uses Bearer, supply Postgres credentials with `X-HTTPgres-Connection-String` (Basic auth can still pair with `X-Api-Key`).

## Incorrect credentials

- Wrong password against a warm pool for another identity does not receive that pool’s connections (identity-isolated pooling — [ADR 0003](adr/0003-identity-isolated-pooling.md)).
- Authorisation failures and SQL errors return SQLSTATE when Postgres provides one.

## What is not implemented

- Mutual TLS client certificates
- Gateway API keys that replace Postgres passwords (keys are optional perimeter only)
- Shared lockout / rate-limit store across replicas

See [threat-model.md](threat-model.md) and [tls.md](tls.md).
