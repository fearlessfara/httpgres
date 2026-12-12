# ADR 0001 — Rust server stack

## Status

Accepted (milestone 1)

## Context

HTTPgres must be a high-concurrency HTTPS SQL gateway in Rust with mature libraries.

## Decision

| Concern | Choice | Rationale |
|---------|--------|-----------|
| Runtime | Tokio | De-facto async runtime; tokio-postgres integrates cleanly |
| HTTP | Axum 0.8 + Hyper + Tower | Ergonomic routing, limits, timeouts, tracing middleware |
| Postgres | tokio-postgres | Native protocol, transactions, typed errors / SQLSTATE |
| Pooling | Custom identity-isolated pools | Need credential-aware keys; stock pools assume one DSN |
| Serde | serde_json | Neon protocol is JSON |
| Metrics | metrics + Prometheus exporter | `/metrics` without heavy OTel for milestone 1 |
| CLI/config | Clap + env vars | Matches compose/K8s configuration style |
| Logging | tracing | Structured logs; passwords filtered by never logging creds |

TLS termination is expected at a reverse proxy for the first milestone. The process listens on plain HTTP (`HTTPGRES_LISTEN_ADDR`). Documented as intentional for local/compose; production should place TLS in front.

## Consequences

- No in-process TLS yet (follow-up).
- Pooling is purpose-built rather than deadpool/bb8 wrappers.
- OpenTelemetry export is deferred; Prometheus is present now.
