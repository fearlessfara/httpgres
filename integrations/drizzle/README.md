# `@httpgres/drizzle`

Drizzle ORM against HTTPgres via `@httpgres/client` and Drizzle’s `neon-http` driver.

## Status: verified (HTTP)

| Capability | HTTP |
|------------|------|
| CRUD (`select` / `insert` / `update` / `delete`) | Verified |
| Atomic `db.batch([...])` | Verified |
| Interactive `db.transaction(async tx => …)` | Unsupported (needs WebSocket) |
| Relational query API | Expected to work (discrete SELECTs); not separately asserted |

## Usage

```ts
import { createHttpgresDrizzle } from "@httpgres/drizzle";
import { pgTable, serial, text } from "drizzle-orm/pg-core";

const users = pgTable("users", {
  id: serial("id").primaryKey(),
  name: text("name").notNull(),
});

const db = createHttpgresDrizzle(process.env.DATABASE_URL!, {
  endpoint: process.env.HTTPGRES_ENDPOINT, // e.g. http://127.0.0.1:8080
});

const rows = await db.select().from(users);
```

Or wire an existing client:

```ts
import { httpgres } from "@httpgres/client";
import { drizzleFromClient } from "@httpgres/drizzle";

const sql = httpgres(DATABASE_URL, { endpoint });
const db = drizzleFromClient(sql);
```

## Tests

Requires a built gateway binary and live Postgres (same roles as `examples/docker-compose/init.sql`):

```bash
cargo build -p httpgres
# build:client runs automatically via npm test (dist/ of @httpgres/client is gitignored)
cd integrations/drizzle && npm install && npm test
```

Not published to npm in this milestone.
