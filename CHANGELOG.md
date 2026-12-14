# Changelog

## [0.6.0] — 2026-12-14

v0.6 performance engineering milestone (#19–#22).

### Gateway / pool

- Protocol-specific single-pass `ResponseFormat` encoder (Neon vs native)
- `ColumnEncoder` + `BoundedWrite` on the warm HTTP path
- Always `ROLLBACK` on recycle; advisory-lock unlock during light recycle
- Cached dirty classification with prepared statements
- Batch prepare pipelining for misses; expanded session-isolation tests

### Packaging / CI

- Distroless Debian 13 runtime + debug container stages
- Native GitHub ARM runners (no QEMU) for multi-arch builds
- Perf regression smoke thresholds in CI

### Packages

- Lockstep `0.6.0` across Rust client, npm packages, Python driver, and GHCR image

## [0.5.0] — 2026-12-14

v0.5 security hardening milestone (HTT-16 / #16).

### Gateway

- Per-IP / per-identity / global request rate limits + bounded concurrent auth
- Optional scoped gateway API keys (`sql` / `metrics` / `ws` / `admin`)
- WebSocket `Origin` allowlist + trusted proxy CIDRs for forwarded client IPs
- `Cache-Control: no-store` on SQL responses
- Keyed credential identity digests (`HTTPGRES_CREDENTIAL_PEPPER`) + password zeroize
- Optional separate management listener for `/metrics`
- Structured audit events without SQL params / credentials

### Packages

- Lockstep `0.5.0` across Rust client, npm packages, Python driver, and GHCR image

## [0.4.0] — 2026-12-14

First public release (v0.4 type-mapping milestone, #15).

### Gateway

- PostgreSQL type mapping for HTTP SQL results: `int2`/`int4`/`float4`/`float8`, lossless `int8`/`numeric` strings, `uuid`, `date`, `timestamp`, `timestamptz`, `interval`, `bytea` (`\x` hex), common arrays, enums, ranges
- Percent-decode connection-string userinfo / database
- `INSERT … RETURNING` command tags use the SQL verb
- Includes prior milestones: identity-isolated pooling (v0.2), warm HTTP path (v0.3)

### Packages

- `httpgres-client` `0.4.0` (crates.io)
- `@httpgres/client` / `@httpgres/drizzle` `0.4.0` (npm)
- Python `httpgres` `0.4.0` (PyPI)
- GHCR image tagged `0.4.0`
