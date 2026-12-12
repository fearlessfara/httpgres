# ADR 0002 — Neon HTTP compatibility as primary wire protocol

## Status

Accepted (milestone 1)

## Context

The product requires `@neondatabase/serverless` to work against self-hosted PostgreSQL through HTTPgres without forking Neon.

## Decision

Implement Neon's observed HTTP SQL protocol as the primary `/sql` surface:

- Headers, body shapes, field metadata, batch envelope, and error fields match Neon proxy + driver.
- Parameters use text-format binding accepted for any PostgreSQL type (same coercion model as Neon `json_to_pg_text`).
- With `Neon-Raw-Text-Output: true` (driver default), cell values are JSON strings containing Postgres text.

A smaller native `/v1/query` API is also provided for non-Neon clients.

## Consequences

- Driver integration tests use the real npm package against HTTPgres.
- WebSocket / wire-protocol Neon modes are out of scope for this milestone.
- Exact binary parity for every Postgres type formatter may need incremental hardening; raw text mode covers the driver path.
