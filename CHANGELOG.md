# Changelog

## [0.4.0] — 2026-12-14

First public release (v0.4 type-mapping milestone).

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
