# ADR 0004 — Transparent WebSocket PostgreSQL wire proxy

## Status

Accepted

## Context

Stateful features (interactive transactions, prepared statements, COPY,
LISTEN/NOTIFY, cursors) require a session pinned to one upstream connection.
The Neon serverless driver tunnels native wire protocol over WebSockets
(`neonConfig.wsProxy`, default path `/v2`).

## Decision

Implement WebSocket mode as a **transparent binary proxy**:

1. Accept WebSocket upgrades on `/v2` (Neon) and `/ws` (native).
2. Open one TCP connection to the allowlisted upstream Postgres per session.
3. Copy binary frames ↔ TCP bytes without interpreting the protocol.
4. Ignore Neon `?address=` for routing (SSRF protection).
5. Enforce max sessions, idle timeout, and max message size.
6. Ship an optional local TCP→WS bridge so unmodified libpq clients work.

## Consequences

- Full protocol fidelity for features Postgres itself supports on a single
  connection.
- No SQL parsing or pooling on the WS path (pooling remains HTTP-only).
- CancelRequest works only as a separate proxied connection (same as native).
- In-process `wss` remains deferred; reverse-proxy TLS is the production path.
