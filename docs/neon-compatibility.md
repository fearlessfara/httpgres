# Neon compatibility

HTTPgres implements Neon’s serverless HTTP SQL surface and WebSocket wire proxy negotiation so existing Neon clients can target a self-hosted Postgres through the gateway.

## HTTP (`POST /sql`)

Verified against `@neondatabase/serverless` in `tests/neon-compat`.

```js
import { neon, neonConfig } from '@neondatabase/serverless';

neonConfig.fetchEndpoint = 'https://db.example.com/sql';
const sql = neon('postgresql://user:pass@ignored/db');
const rows = await sql`SELECT ${1}::int AS n`;
```

Supported:

- Single parameterised queries
- Atomic multi-query batches / transactions
- Neon headers (`Neon-Connection-String`, raw text / array mode, batch isolation flags)
- SQLSTATE-shaped errors

Protocol details: [protocol.md](protocol.md). Design note: [ADR 0002](adr/0002-neon-http-compatibility.md).

## WebSocket

```js
import { Client, neonConfig } from '@neondatabase/serverless';
import ws from 'ws';

neonConfig.webSocketConstructor = ws;
neonConfig.useSecureWebSocket = true; // behind TLS / Tunnel
neonConfig.wsProxy = () => 'db.example.com/v2';
neonConfig.pipelineConnect = false;

const client = new Client('postgresql://user:pass@ignored/db');
await client.connect();
```

- `?address=host:port` from Neon’s `wsProxy` helper is accepted and **ignored** for routing.
- Prefer `wss` via external TLS termination.
- Experimental Neon `subtls` (Postgres-SSL-over-WS) is **out of scope**; use `forceDisablePgSSL=true` and terminate TLS at the proxy/Tunnel.

More: [websocket.md](websocket.md).

## Official drivers vs Neon SDK

| Client | Role |
|--------|------|
| `@neondatabase/serverless` | Upstream Neon SDK pointed at HTTPgres endpoints |
| `@httpgres/client` | First-party TS client (same `/sql` shape) |
| `httpgres` (Python) / `httpgres-client` (Rust) | First-party HTTP clients |

## Gaps

| Item | Status |
|------|--------|
| Neon HTTP driver suite | Verified |
| Neon WS `Client` | Verified (compat harness) |
| Scalar / array / enum / range JSON encoding | Verified (v0.4) |
| Percent-decoded connection-string credentials | Verified |
| Neon Prisma adapter | Unverified / unsupported |
| `subtls` SSL-over-WS | Unsupported |
| Composite / multirange rich JSON | Best-effort (`\x` hex) |
