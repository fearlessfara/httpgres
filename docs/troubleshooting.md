# Troubleshooting

## Gateway will not start

| Symptom | Likely cause | Fix |
|---------|--------------|-----|
| Exit about TLS / cleartext | Non-loopback listen without TLS flags | Set cert/key, or `HTTPGRES_TLS_TERMINATED_EXTERNALLY=true`, or bind `127.0.0.1` |
| Cannot reach upstream | Wrong `HTTPGRES_UPSTREAM_HOST`/`PORT` | Use the Postgres service name in Compose (`postgres`) or host IP |
| Port in use | Another process on 8080 | Change `HTTPGRES_LISTEN_ADDR` |

## HTTP `401` / auth failures

- Confirm user/password/database exist in Postgres (`examples/docker-compose/init.sql`).
- Remember connection-string **host is ignored**; upstream must already allow that role.
- After repeated failures: HTTP `429` + `Retry-After` means auth lockout — wait `HTTPGRES_AUTH_LOCKOUT_SECS` or restart the process (lab only).

## HTTP `413` / truncated responses

- Body larger than `HTTPGRES_MAX_REQUEST_BYTES` (default 1 MiB).
- Result larger than `HTTPGRES_MAX_RESPONSE_BYTES` (default 4 MiB) — reduce the result set or raise the limit deliberately.

## Timeouts

- `statement_timeout` / `HTTPGRES_STATEMENT_TIMEOUT_MS`
- Pool acquire: `HTTPGRES_ACQUIRE_TIMEOUT_MS` (pool exhausted — lower concurrency or raise caps carefully)
- Client-side `AbortSignal` / httpx / reqwest timeouts

## Neon / driver cannot connect

- HTTP: `fetchEndpoint` must include `/sql` for Neon SDK; `@httpgres/client` uses the gateway origin and appends `/sql`.
- WS: `wsProxy` should target `/v2`; set `useSecureWebSocket` to match TLS; disable experimental `subtls`.
- CORS is not required for server-to-server; browser calls need your own CORS proxy if applicable.

## WebSocket / bridge

- Text frames are rejected — clients must send binary PostgreSQL frames.
- Bridge must reach a reachable `ws://` or `wss://` endpoint (`HTTPGRES_BRIDGE_ENDPOINT`).
- Session capped by `HTTPGRES_MAX_WS_SESSIONS` / bridge max sessions.

## ORM surprises

- Interactive `db.transaction` / SQLAlchemy non-AUTOCOMMIT sessions fail on HTTP — use atomic batches or WS/bridge ([orm-compatibility.md](orm-compatibility.md)).
- Drizzle CI needs `@httpgres/client` built first (`npm run build` in `drivers/typescript`).

## Metrics / readiness

- `/ready` failing while `/health` ok: usually upstream connectivity — check Postgres and network policy.
- Empty metrics: ensure scrapes hit the same process that served traffic.

## Still stuck

Collect: gateway version/`--help`, listen/upstream env (redact passwords), one failing request with SQLSTATE, and whether the path is HTTP vs WS. See [security.md](security.md) before sharing logs publicly.
