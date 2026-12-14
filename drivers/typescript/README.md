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
