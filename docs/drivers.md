# Official drivers

Packages are prepared for registry publishing but are **not published** until authorised. Install from the monorepo for now.

| Language | Package | Path | Registry (future) |
|----------|---------|------|-------------------|
| TypeScript / JS | `@httpgres/client` | `drivers/typescript` | npm |
| Rust | `httpgres-client` | `crates/client` | crates.io |
| Python | `httpgres` | `drivers/python` | PyPI |

All three speak Neon-compatible `POST /sql` over HTTPS. Interactive sessions use WebSocket `/v2` or the TCP bridge with ordinary `pg` / `psycopg` / `tokio-postgres` clients — not these HTTP packages.

## TypeScript — `@httpgres/client`

```bash
npm install ./drivers/typescript
```

```ts
import { httpgres } from '@httpgres/client';

const sql = httpgres(process.env.DATABASE_URL!, {
  endpoint: process.env.HTTPGRES_ENDPOINT!,
});

const rows = await sql`SELECT * FROM users WHERE id = ${123}`;
const [a, b] = await sql.transaction([
  sql`INSERT INTO users(name) VALUES (${'Ada'})`,
  sql`SELECT id, name FROM users ORDER BY id`,
]);
```

Works in Node 18+, Bun, Deno, Cloudflare Workers, and AWS Lambda (Fetch). Full notes: [`drivers/typescript/README.md`](../drivers/typescript/README.md).

## Rust — `httpgres-client`

```toml
httpgres-client = { path = "crates/client" }
# future: httpgres-client = "0.1"
```

```rust
use httpgres_client::Client;

let client = Client::builder()
    .endpoint("https://db.example.com")
    .connection_string("postgresql://user:pass@ignored/db")
    .build()?;
let rows = client.query("SELECT $1::int AS n", &[42.into()]).await?;
```

The server binary crate remains `httpgres`; the client crate is named `httpgres-client` to avoid a Cargo name clash. `publish = false` until release authorisation.

## Python — `httpgres`

```bash
pip install -e "./drivers/python[dev]"
# ORM extras: pip install -e "./drivers/python[orm]"
```

```python
import httpgres

with httpgres.connect(
    "postgresql://user:pass@localhost/db",
    endpoint="https://db.example.com",
) as conn:
    with conn.cursor() as cur:
        cur.execute("SELECT %s::int AS n", (123,))
        print(cur.fetchall())
```

DB-API 2.0 cursors, sync + async, atomic `execute_batch`. SQLAlchemy dialect: `postgresql+httpgres://` — see [orm-compatibility.md](orm-compatibility.md).

## Capability summary

| Feature | HTTP drivers |
|---------|--------------|
| Parameterised SQL | Yes |
| Atomic batches | Yes |
| SQLSTATE errors | Yes |
| Abort / timeouts | Yes |
| Interactive `BEGIN` | No — use WS / bridge |
| `LISTEN` / `COPY` / cursors | No — use WS / bridge |

Transport matrix: [http-vs-websocket.md](http-vs-websocket.md).

## Independent stateless reads

The optional read grouping API targets `POST /sql/reads`. It requires a gateway with that route. Each member has its own transaction and SQL outcome. A group uses one network request and serial server execution. Compare with concurrent HTTP for your own workload before adopting it. For writes and shared snapshots use the existing transaction API.

- TypeScript creates a request-scoped queue with `const read = sql.readGroup()`. Concurrent calls such as `read("SELECT $1::int", [1])` join that queue. See the [TypeScript examples](../drivers/typescript/README.md) for limits, cancellation and optional WebSocket pooling.
- Rust accepts `client.read_group(&queries, &QueryOptions::default()).await`, where queries have the same type as in `batch`. The outer result reports request failures. Each inner result is a query result or SQL error.
- Python accepts `conn.read_group([("SELECT $1::int", [1]), ("SELECT 1/0", [])])`, with the same API on async connections using `await`. Use PostgreSQL placeholders. Each returned item is a QueryResult or DatabaseError instance. Whole-request errors raise normally.
