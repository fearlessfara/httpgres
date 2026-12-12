# WebSocket PostgreSQL wire transport

Version: `0.1` (milestone)

HTTPgres proxies the **native PostgreSQL wire protocol** over WebSockets. Each
session is pinned to exactly one upstream TCP connection to the allowlisted
Postgres host. The gateway does not parse SQL on this path.

## Endpoints

| Path | Purpose |
|------|---------|
| `GET /v2` | Neon-compatible WebSocket endpoint (default `neonConfig.wsProxy`) |
| `GET /ws` | Native HTTPgres WebSocket endpoint |

Upgrade with standard WebSocket handshake. Frames must be **binary** and carry
raw PostgreSQL protocol bytes. Text frames are rejected.

### Neon driver configuration

```js
import { Client, neonConfig } from '@neondatabase/serverless';
import ws from 'ws';

neonConfig.webSocketConstructor = ws;
neonConfig.useSecureWebSocket = false; // local cleartext; use true behind TLS
neonConfig.wsProxy = (host, port) => `127.0.0.1:8080/v2`;
// or string form (driver appends ?address=host:port):
// neonConfig.wsProxy = '127.0.0.1:8080/v2';
neonConfig.pipelineConnect = 'password'; // requires cleartext password auth

const client = new Client('postgresql://user:pass@ignored-host/db');
await client.connect();
```

`?address=host:port` is accepted for Neon `wsProxy` compatibility and **ignored
for routing**. Upstream host/port always come from `HTTPGRES_UPSTREAM_*`
(SSRF protection).

Place TLS termination in front for production (`wss://`). The process itself
listens for cleartext `ws://` in this milestone (same as HTTP).

## Supported behaviour

Because this mode is a transparent byte proxy, the following work when the
upstream PostgreSQL server supports them:

- Interactive transactions (`BEGIN` / `COMMIT` / `ROLLBACK`)
- Savepoints
- Extended query protocol and prepared statements
- Session variables (`SET` / `SHOW`)
- Temporary tables
- Cursors
- `COPY`
- `LISTEN` / `NOTIFY` (while the WebSocket remains open)
- PostgreSQL cancellation via a **separate** WebSocket/TCP session that carries
  a CancelRequest (same as native Postgres; the cancel key comes from
  BackendKeyData on the original session)

## Universal TCP bridge

Unmodified clients (psql, JDBC, libpq, tokio-postgres, …) can use a local bridge:

```bash
httpgres bridge \
  --listen 127.0.0.1:5432 \
  --endpoint ws://127.0.0.1:8080/v2
```

The bridge binds to **localhost by default**. Non-loopback listen addresses are
allowed but logged as a warning.

Then connect as usual:

```bash
psql "postgresql://httpgres_a:password_a@127.0.0.1:5432/db_a"
```

## Limits and security

| Setting | Env | Default |
|---------|-----|---------|
| Max WS sessions | `HTTPGRES_MAX_WS_SESSIONS` | `128` |
| Idle timeout | `HTTPGRES_WS_IDLE_TIMEOUT_MS` | `300000` (5m) |
| Max message size | `HTTPGRES_WS_MAX_MESSAGE_BYTES` | `16MiB` |

- Sessions are never multiplexed onto a shared upstream connection.
- Idle sessions are closed after the configured timeout.
- New sessions are rejected with WebSocket close `1013` when at the limit.
- Passwords travel inside the PostgreSQL startup/auth messages; they are not
  logged by HTTPgres.
- Metrics: `httpgres_websocket_sessions`, `httpgres_ws_sessions_total`,
  `httpgres_ws_rejected_total`, `httpgres_ws_idle_timeouts_total`,
  `httpgres_ws_address_param_ignored_total`.

## Known limitations / unsupported bits

Documented honestly for this milestone:

| Item | Status |
|------|--------|
| In-process TLS (`wss` on the gateway itself) | Not yet; terminate TLS at a reverse proxy |
| Neon experimental pure-JS Postgres TLS (`subtls` / `forceDisablePgSSL=false`) | Not supported; use `forceDisablePgSSL=true` (driver default) over `wss` |
| Interpreting or rewriting wire messages | Not done — transparent proxy only |
| Multiplexed / pooled WS sessions | Intentionally unsupported (session pinning required) |
| Guaranteed cancel if the cancel key never reached the client | Same as direct Postgres |
| Gateway-level auth on the WS path | Not yet; Postgres auth is the source of truth |
| Bridging to arbitrary client-chosen upstream hosts | Never — allowlisted upstream only |
