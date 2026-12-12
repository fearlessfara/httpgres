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
- Set `HTTPGRES_TRUST_FORWARDED_HEADERS=true` only when a trusted proxy is the sole ingress.
- Scrape `/metrics` on a private network; do not expose metrics publicly without access control.
- Prefer `HTTPGRES_LOG_FORMAT=json` and ship logs without query parameter redaction gaps (passwords already omitted).
- Cap `HTTPGRES_MAX_CONNECTIONS` relative to Postgres `max_connections`.

## Must not

- Automatically retry writes after ambiguous network failures.
- Run with `HTTPGRES_TRUSTED_LOCAL=true` on a publicly reachable interface.
- Claim mTLS or gateway bearer-token auth (not implemented).

## Upstream Postgres TLS

HTTP mode currently uses `NoTls` to Postgres under the private-network assumption (Compose / VPC). If the gateway↔Postgres path crosses an untrusted network, terminate that risk with network controls first; upstream `sslmode` support is a planned hardening item.

## Reporting

Security issues: open a private advisory or email the repository owner. Do not file public issues with exploit details.
