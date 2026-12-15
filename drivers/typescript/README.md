# `@httpgres/client`

Official HTTPgres **HTTP-mode** TypeScript/JavaScript client.

Works with Node.js, Bun, Deno, Cloudflare Workers, AWS Lambda, and other Fetch environments.

## Install

```bash
# from the monorepo (not published yet)
npm install ./drivers/typescript
```

## Usage

```ts
import { httpgres } from "@httpgres/client";

const sql = httpgres(process.env.DATABASE_URL!, {
  endpoint: "https://db.example.com",
});

const users = await sql`
  SELECT * FROM users WHERE id = ${123}
`;

const full = await sql.query("SELECT $1::int AS n", [1], {
  fullResults: true,
  signal: AbortSignal.timeout(5_000),
});

const [inserted, listed] = await sql.transaction([
  sql`INSERT INTO users(name) VALUES (${"Ada"})`,
  sql`SELECT id, name FROM users ORDER BY id`,
]);
// sql.batch([...]) is an alias — one atomic HTTP round trip.

const sqlWithTiming = httpgres(process.env.DATABASE_URL!, {
  endpoint: "https://db.example.com",
  onDiagnostics: (d) => {
    // Optional; does not change query return types.
    console.log(d.clientDurationMs, d.serverTimingEntries);
  },
});
```

Reuse one client across warm Lambda / Workers invocations so HTTP keep-alive can work. Do not construct a new client per query.

`autoBatch` is intentionally unsupported — the batch endpoint is transactional; use `sql.batch` / `sql.transaction` explicitly. See [docs/serverless.md](../../docs/serverless.md).

## HTTP vs WebSocket

This package speaks Neon-compatible `POST /sql` only:

| Supported (HTTP) | Not supported here |
|------------------|--------------------|
| Parameterised queries | Interactive `BEGIN`/`COMMIT` sessions |
| Atomic batch transactions | Savepoints, cursors, LISTEN/NOTIFY |
| AbortSignal cancellation | Prepared-statement sessions |
| Structured SQLSTATE errors | COPY, temporary tables, session GUCs |

Use WebSocket `/v2` or `httpgres bridge` with a conventional `pg` client for session-oriented ORM features. See [docs/websocket.md](../../docs/websocket.md).

Packages are prepared for npm but **not published** until authorised — install from this directory.

## License

Apache-2.0

### Independent read groups

Create one group per incoming request. Calls queued in the same microtask share a POST to `/sql/reads`. Use only stateless reads that can run independently. Calls to the ordinary query API are never grouped automatically.

```ts
const read = sql.readGroup({ maxQueries: 20, maxBytes: 262144, signal });
const [user, orders] = await Promise.allSettled([
  read("SELECT name FROM users WHERE id=$1", [userId]),
  read("SELECT id FROM orders WHERE user_id=$1", [userId]),
]);
```

Each read uses a separate read-only transaction on one checked-out connection. Statements run sequentially on the server and can observe different snapshots. A PostgreSQL statement error rejects its own promise. Transport errors, cancellation, a deadline or a response size violation can fail the whole group. Exceeding the configured group size starts another request. An oversized single query is rejected locally. No retry or fallback occurs on older gateways. Use `sql.batch` for atomic work. Use a separate client per credential context.

### Interactive transactions

The optional `@httpgres/client/ws` export uses the `@neondatabase/serverless` v1 peer. Install the peer and use a runtime with WebSocket support, or supply a compatible `webSocketConstructor` for custom upgrade headers. The HTTP import has no WebSocket runtime dependency.

```ts
import { createPool, transaction } from "@httpgres/client/ws";
const pool = createPool({ connectionString, endpoint: "wss://db.example.com/v2", max: 4 });
pool.on("error", handleIdleError);
const rows = await transaction(pool, async client => {
  const { rows } = await client.query("SELECT id FROM orders WHERE id=$1 FOR UPDATE", [id]);
  if (rows.length) await client.query("UPDATE orders SET seen=true WHERE id=$1", [id]);
  return rows;
});
// On process shutdown
await pool.end();
```

Pool creation is lazy. Each socket pins a PostgreSQL connection. Configure `max`, `idleTimeoutMillis`, `connectionTimeoutMillis` and `maxLifetimeSeconds` for your deployment. Use WSS outside loopback. The callback must leave transaction control to the helper. Failed commits are never replayed. Use HTTP for independent short-lived work.
