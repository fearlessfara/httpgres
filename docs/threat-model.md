# HTTPgres threat model

## Assets

- PostgreSQL credentials presented by clients (passwords in Neon connection strings / Basic auth).
- SQL confidentiality and integrity for authorised identities.
- Pooled upstream sessions (must never be shared across credential identities).
- Availability of the gateway and upstream Postgres.

## Actors

| Actor | Capability |
|-------|------------|
| Legitimate app / serverless client | Holds valid DB user/password; speaks HTTPS or WSS to the gateway (or HTTP in trusted local). |
| Network attacker (on-path) | Can observe/modify cleartext if TLS is absent or broken. |
| Unauthenticated Internet client | Can reach the public listener if exposed; may brute-force passwords or send large/malicious payloads. |
| Compromised low-privilege DB user | Can run SQL allowed by Postgres for that role; must not gain other identities’ pools or credentials. |
| Reverse proxy / Cloudflare Tunnel operator | Terminates TLS; may inject forwarded headers; sits on the trusted ingress path. |

## Trusted boundaries

```text
                    UNTRUSTED
         +---------------------------+
         |  Clients / public Internet|
         +-------------+-------------+
                       | TLS required
                       v
         +---------------------------+
         | Reverse proxy / Tunnel    |  <-- TLS trust boundary (when used)
         | (optional but recommended)|
         +-------------+-------------+
                       | private HTTP(S)
                       v
         +---------------------------+
         | HTTPgres process          |  <-- application trust boundary
         | auth abuse controls       |
         | identity-isolated pools   |
         | size/timeouts/SSRF deny   |
         +-------------+-------------+
                       | private Postgres protocol
                       v
         +---------------------------+
         | PostgreSQL                |  <-- data authority (RBAC / RLS)
         +---------------------------+
```

1. **TLS boundary** — Prefer terminating TLS at Cloudflare Tunnel or a reverse proxy, *or* enable in-process TLS. Plain HTTP is only for loopback / `HTTPGRES_TRUSTED_LOCAL` / explicit `HTTPGRES_TLS_TERMINATED_EXTERNALLY`.
2. **Gateway boundary** — Clients never choose the upstream host/port (SSRF protection). Connection-string hosts are ignored for routing.
3. **Credential boundary** — Pool keys include a password-derived identity digest so a wrong password never receives another identity’s connection. Passwords are never logged or used as metric labels.
4. **Postgres boundary** — Authorisation (roles, grants, RLS) is enforced by PostgreSQL. The gateway does not elevate privileges.

## Controls (this hardening phase)

| Threat | Control |
|--------|---------|
| Cleartext credential theft | TLS enforcement outside trusted local; proxy-TLS docs |
| Password spraying / brute force | Per-(client IP, username) failure window + lockout; bounded tracker |
| SSRF via connection string host | Allowlisted `HTTPGRES_UPSTREAM_HOST`/`PORT` only |
| Oversized body / response DoS | `HTTPGRES_MAX_REQUEST_BYTES` / `MAX_RESPONSE_BYTES` (tight defaults) |
| Slow / stuck queries | Statement + HTTP timeouts; idle-in-transaction timeout |
| Pool exhaustion | Global + per-identity caps; idle cleanup task |
| Cross-user session reuse | Identity-isolated pools (see ADR 0003) |
| Secret leakage in logs/metrics | Structured logs omit passwords; no password digests as labels |
| Forwarded-header spoofing | `X-Forwarded-For` ignored unless `HTTPGRES_TRUST_FORWARDED_HEADERS=true` |
| Ambiguous write retry | Clients must not auto-retry writes after ambiguous network failure (documented; drivers follow) |

## Explicit non-goals (current)

- Mutual TLS client authentication (planned).
- Gateway-level bearer tokens replacing Postgres passwords.
- Extra gateway auth on the WebSocket upgrade beyond Postgres startup credentials (sessions authenticate via the wire protocol).
- Automatic upstream Postgres TLS negotiation (network isolation assumed for Compose).

## Residual risks

- If `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true` but the listener is reachable without the proxy, clients can speak cleartext. Bind privately and firewall.
- Auth lockout is in-memory per process (resets on restart; not shared across replicas). Pair with edge rate limits at the proxy when scaling horizontally.
- Parameterised queries mitigate injection *when clients use params*; raw SQL from a compromised credential still executes with that role’s privileges.

## Related

- [TLS deployment](tls.md)
- [ADR 0003 — Identity-isolated pooling](adr/0003-identity-isolated-pooling.md)
