# Serverless SDK performance

HTTPgres HTTP SDKs are designed for AWS Lambda, Cloudflare Workers, and other
short-lived runtimes. This page covers connection reuse, explicit batching,
optional diagnostics, and why automatic batching is deferred.

## HTTP keep-alive / client reuse

| SDK | Reuse pattern |
|-----|----------------|
| Rust `httpgres-client` | One `Client` (clones share the same reqwest pool). Keep-alive + idle pool configured in `ClientBuilder::build`. |
| TypeScript `@httpgres/client` | Reuse the `httpgres(...)` function result. Runtime `fetch` / undici keeps connections when the isolate stays warm. |
| Python `httpgres` | Reuse `connect()` / `connect_async()` (or inject a shared `httpx.Client`). Default limits: 8 keep-alive, 90s expiry. |

Do **not** construct a new client per query on the warm path.

Measure cold vs warm with:

```bash
./scripts/perf/run-sdk-cold-warm.sh
```

## Explicit batching (one HTTP RTT)

All three SDKs expose an atomic multi-statement API:

```ts
const [user, orders] = await sql.batch([
  sql`SELECT * FROM users WHERE id = ${id}`,
  sql`SELECT * FROM orders WHERE user_id = ${id}`,
]);
// sql.transaction([...]) is the same endpoint (alias).
```

```rust
client.batch(&[
    ("SELECT * FROM users WHERE id = $1", vec![json!(id)]),
    ("SELECT * FROM orders WHERE user_id = $1", vec![json!(id)]),
], &BatchOptions::default()).await?;
```

```python
conn.execute_batch([
    ("SELECT * FROM users WHERE id = %s", (id,)),
    ("SELECT * FROM orders WHERE user_id = %s", (id,)),
])
```

Semantics: **one transaction** on the gateway. Any statement failure rolls back
the whole batch. That is the network win (one RTT) and the correctness contract.

## Automatic batching (`autoBatch`) — deferred

Opt-in same-tick automatic batching is **not** implemented.

The Neon-compatible `/sql` batch endpoint is transactional. Silently merging
independent queries into that endpoint would change commit and error semantics.
A safe auto-batch mode would need a separate non-transactional multi-query
protocol. Until that exists, use explicit `batch` / `transaction` /
`execute_batch`.

## Optional diagnostics / Server-Timing

Gateway operators can enable `--server-timing` (off by default). SDKs expose
hooks that do **not** change query return types:

```ts
const sql = httpgres(url, {
  endpoint,
  onDiagnostics: (d) => console.log(d.clientDurationMs, d.serverTimingEntries),
});
```

```rust
Client::builder(conn)
    .endpoint(endpoint)
    .on_diagnostics(|d| {
        eprintln!("{:?} {:?}", d.client_duration, d.server_timing_entries);
    })
    .build()
    .await?;
```

```python
def on_diag(d):
    print(d.client_duration_ms, d.server_timing_entries)

conn = httpgres.connect(url, endpoint=endpoint, on_diagnostics=on_diag)
```

Inspect with curl when the gateway flag is on:

```bash
curl -sD - -o /dev/null \
  -H 'content-type: application/json' \
  -H "Neon-Connection-String: $DATABASE_URL" \
  --data '{"query":"SELECT 1","params":[]}' \
  http://127.0.0.1:8080/sql
# look for: Server-Timing: pool;dur=..., db;dur=..., ...
```

## Related

- [observability.md](observability.md) — Server-Timing operator flags
- [performance.md](performance.md) — bench reproduction
- [websocket.md](websocket.md) — session-oriented workloads (not HTTP SDKs)
