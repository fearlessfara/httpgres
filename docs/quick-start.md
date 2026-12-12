# Five-minute quick start

Goal: run HTTPgres against PostgreSQL and execute one parameterised query over HTTP.

## 1. Start Postgres + gateway

```bash
docker compose up --build -d
# gateway: http://127.0.0.1:8080
# demo:    httpgres_a / password_a → db_a
```

Without Docker, point a local binary at an existing Postgres 14+:

```bash
cargo run -p httpgres -- \
  --upstream-host 127.0.0.1 \
  --upstream-port 5432 \
  --listen-addr 127.0.0.1:8080
```

Seed demo roles with `examples/docker-compose/init.sql` if needed.

## 2. Health check

```bash
curl -sf http://127.0.0.1:8080/health
curl -sf http://127.0.0.1:8080/ready
```

## 3. Run a query

```bash
curl -s http://127.0.0.1:8080/sql \
  -H 'content-type: application/json' \
  -H 'Neon-Connection-String: postgresql://httpgres_a:password_a@localhost/db_a' \
  -H 'Neon-Raw-Text-Output: true' \
  -H 'Neon-Array-Mode: true' \
  -d '{"query":"SELECT $1::int AS n","params":[42]}'
```

## 4. Use an official driver (optional)

```bash
cd drivers/typescript && npm install && npm run build
```

```js
import { httpgres } from '@httpgres/client';

const sql = httpgres('postgresql://httpgres_a:password_a@localhost/db_a', {
  endpoint: 'http://127.0.0.1:8080',
});
console.log(await sql`SELECT ${42}::int AS n`);
```

## Next steps

| Topic | Doc |
|-------|-----|
| Connection strings & auth | [authentication.md](authentication.md) |
| Pooling limits | [pooling.md](pooling.md) |
| Docker / K8s / Tunnel | [deployment.md](deployment.md) |
| Neon clients | [neon-compatibility.md](neon-compatibility.md) |
| Drivers | [drivers.md](drivers.md) |
| Production TLS | [tls.md](tls.md) |
