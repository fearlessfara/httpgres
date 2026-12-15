# HTTPgres HTTP SQL protocol

Version: `0.1` (milestone)

HTTPgres speaks two HTTP SQL surfaces:

1. **Neon-compatible** `POST /sql` — first-class interoperability with `@neondatabase/serverless`.
2. **Native** `POST /v1/query` — HTTPgres-oriented JSON API (Basic auth + database header).

Both execute parameterised SQL against an allowlisted upstream PostgreSQL server. Client-supplied hosts in connection strings are **ignored** for routing; only username, password, and database are taken from credentials.

## Neon-compatible endpoint

### Request

```http
POST /sql HTTP/1.1
Content-Type: application/json
Neon-Connection-String: postgresql://user:password@ignored-host/dbname
Neon-Raw-Text-Output: true
Neon-Array-Mode: true
```

Observed from upstream `@neondatabase/serverless` (`src/http/index.ts`) and Neon proxy (`proxy/src/serverless/sql_over_http.rs`).

| Header | Meaning |
|--------|---------|
| `Neon-Connection-String` | PostgreSQL URI; user/password/database are used |
| `Neon-Raw-Text-Output` | `true` → cell values are Postgres text (JSON strings) |
| `Neon-Array-Mode` | `true` → each row is a JSON array |
| `Neon-Batch-Isolation-Level` | `ReadUncommitted` / `ReadCommitted` / `RepeatableRead` / `Serializable` |
| `Neon-Batch-Read-Only` | `true` for `READ ONLY` batch transactions |
| `Neon-Batch-Deferrable` | `true` for `DEFERRABLE` batch transactions |
| `Neon-Pool-Opt-In` | Accepted for compatibility (pooling is always on) |

### Single query body

```json
{
  "query": "SELECT $1::int AS n",
  "params": [123],
  "arrayMode": null
}
```

Parameters are converted like Neon proxy `json_to_pg_text`:

- JSON `null` → SQL NULL
- strings → raw text (not JSON-quoted)
- numbers / bools / objects → JSON text
- arrays → Postgres array literals (`{...}`)

Parameters are bound with the PostgreSQL text format and never concatenated into SQL.

### Result value encoding

When `Neon-Raw-Text-Output` is absent/false, cells use JSON-native types where safe:

| PostgreSQL | JSON |
|------------|------|
| `bool` | boolean |
| `int2` / `int4` | number |
| `int8` / `numeric` | string (lossless) |
| `float4` / `float8` | number (non-finite → string) |
| `uuid` / `date` / `timestamp` / `timestamptz` / `interval` | string |
| `bytea` | `\x` hex string |
| `json` / `jsonb` | object/array |
| arrays of the above | JSON array |
| enums | string (label) |
| ranges | Postgres text form (e.g. `[1,10)`) |

`dataTypeModifier` comes from the RowDescription typmod. Command tags follow the SQL verb (`INSERT … RETURNING` → `INSERT`), not whether columns were returned.

### Batch body

```json
{
  "queries": [
    { "query": "INSERT INTO t(id) VALUES ($1)", "params": [1] },
    { "query": "SELECT id FROM t", "params": [] }
  ]
}
```

Batches run in a single atomic transaction. On any error the transaction is rolled back and the connection is not reused until reset.

### Success response (single)

```json
{
  "fields": [
    {
      "name": "n",
      "dataTypeID": 23,
      "tableID": 0,
      "columnID": 0,
      "dataTypeSize": 4,
      "dataTypeModifier": -1,
      "format": "text"
    }
  ],
  "rows": [["123"]],
  "command": "SELECT",
  "rowCount": 1,
  "rowAsArray": true
}
```

### Success response (batch)

```json
{
  "results": [ { "...": "same shape as single" } ]
}
```

### Error response

HTTP `400` with a Neon-compatible body:

```json
{
  "message": "...",
  "severity": "ERROR",
  "code": "42601",
  "detail": null,
  "hint": null,
  "position": null,
  "schema": null,
  "table": null,
  "column": null,
  "dataType": null,
  "constraint": null,
  "file": null,
  "line": null,
  "routine": null
}
```

`code` is the PostgreSQL SQLSTATE when available.

## Native endpoint

```http
POST /v1/query
Authorization: Basic base64(user:password)
X-HTTPgres-Database: dbname
Content-Type: application/json
```

```json
{
  "query": "SELECT $1::int AS id",
  "params": [1]
}
```

Or atomic batch:

```json
{
  "queries": [
    { "query": "INSERT INTO t(id) VALUES ($1)", "params": [1] },
    { "query": "SELECT id FROM t ORDER BY id", "params": [] }
  ],
  "isolationLevel": "ReadCommitted",
  "readOnly": false
}
```

Response rows are objects keyed by column name.

## Operational endpoints

| Path | Purpose |
|------|---------|
| `GET /health` | Liveness |
| `GET /ready` | Readiness |
| `GET /metrics` | Prometheus metrics |

## WebSocket wire transport

See [websocket.md](websocket.md) for the stateful PostgreSQL wire-over-WebSocket
protocol (`/v2`, `/ws`), Neon `wsProxy` compatibility, the local TCP bridge, and
documented limitations.

## Limits

Configurable via CLI / env:

- request body size (`HTTPGRES_MAX_REQUEST_BYTES`)
- response size (`HTTPGRES_MAX_RESPONSE_BYTES`)
- statement timeout (`HTTPGRES_STATEMENT_TIMEOUT_MS`)
- pool / connection caps
- WebSocket session cap / idle timeout / max message size (`HTTPGRES_MAX_WS_SESSIONS`, `HTTPGRES_WS_IDLE_TIMEOUT_MS`, `HTTPGRES_WS_MAX_MESSAGE_BYTES`)

## Security notes

- Passwords are never logged; pool keys use an opaque credential digest, not plaintext.
- Metrics use opaque numeric `pool_id` values — never password hashes or connection strings.
- Wrong passwords never receive a connection from a pool authenticated under a different password for the same username.
- Upstream host/port come only from server configuration (SSRF protection).
- WebSocket `?address=` (Neon) is ignored for routing; sessions are never multiplexed.

## Independent reads

`POST /sql/reads` uses the SQL authentication headers and accepts a nonempty `queries` array in the existing Neon batch shape. It shares the configured request size, statement count, deadline and aggregate response limits. Each statement runs sequentially in a separate PostgreSQL read-only transaction that is rolled back before the next statement. The connection is marked dirty for recycling. No shared snapshot or atomicity is promised. Only use stateless independent queries. Session-level effects such as advisory locks may survive transaction boundaries.

The response is an ordered `results` array containing normal Neon results or an object with an `error` key holding the PostgreSQL error body. Whole-request failures include authentication, timeout, connection failure, rollback failure and exceeding the aggregate response limit. This route does not interpret transaction options. Existing `POST /sql` batches remain atomic.
