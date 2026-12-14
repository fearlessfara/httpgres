# Production security

Operational checklist for deploying HTTPgres. Deep dive: [threat-model.md](threat-model.md), [tls.md](tls.md).

## Must

1. **Encrypt client traffic** — Cloudflare Tunnel / reverse-proxy TLS, or in-process `HTTPGRES_TLS_CERT` / `HTTPGRES_TLS_KEY`.
2. **Do not expose the gateway port** on the public Internet without a Tunnel or equivalent.
3. **Keep upstream allowlisted** — never pass client-controlled hosts through to Postgres (built-in SSRF deny).
4. **Size limits** — keep `HTTPGRES_MAX_REQUEST_BYTES` / `MAX_RESPONSE_BYTES` / statement timeouts enabled.
5. **Auth lockout** — leave defaults on; add edge rate limits when running multiple replicas.
6. **Secrets** — supply DB passwords only from clients or secret stores; never log connection strings.
7. **Postgres RBAC / RLS** — grant least privilege per application role; the gateway does not elevate.

## Should

- Bind to loopback behind a local proxy when possible.
- Set `HTTPGRES_TRUST_FORWARDED_HEADERS=true` only when a trusted proxy is the sole ingress; prefer `HTTPGRES_TRUSTED_PROXY_CIDRS` so only those peers may supply `X-Forwarded-For` / `X-Real-IP`.
- Enable request rate limits (`HTTPGRES_RATE_LIMIT_*`) and keep `HTTPGRES_AUTH_MAX_CONCURRENT` bounded.
- Optionally require gateway API keys (`HTTPGRES_API_KEYS`) in addition to Postgres passwords; scopes: `sql`, `metrics`, `ws`, `admin`.
- Restrict WebSocket `Origin` with `HTTPGRES_WS_ALLOWED_ORIGINS` for browser clients.
- Scrape `/metrics` via `HTTPGRES_MGMT_LISTEN_ADDR` on a private interface (or require the `metrics` API-key scope); do not expose metrics publicly without access control.
- Set `HTTPGRES_CREDENTIAL_PEPPER` so pool identity digests are keyed per deployment.
- Prefer `HTTPGRES_LOG_FORMAT=json`; audit events (`HTTPGRES_AUDIT_LOG`, target `httpgres_audit`) omit SQL parameters and credentials. SQL responses set `Cache-Control: no-store`.
- Cap `HTTPGRES_MAX_CONNECTIONS` relative to Postgres `max_connections`.

## Must not

- Automatically retry writes after ambiguous network failures.
- Run with `HTTPGRES_TRUSTED_LOCAL=true` on a publicly reachable interface.
- Treat gateway API keys as a substitute for Postgres RBAC (they are an optional perimeter gate only).

## Upstream Postgres TLS

Upstream Postgres TLS is configurable via `HTTPGRES_UPSTREAM_SSLMODE` (`disable`, `require`, `verify-ca`, `verify-full`) and optional `HTTPGRES_UPSTREAM_SSLROOTCERT`. Prefer `verify-full` when the gateway↔Postgres path crosses an untrusted network.

## Reporting

Security issues: open a private advisory or email the repository owner. Do not file public issues with exploit details.
