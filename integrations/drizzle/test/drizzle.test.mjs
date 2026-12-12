import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";

import { integer, pgTable, text, serial } from "drizzle-orm/pg-core";
import { eq, sql } from "drizzle-orm";

import { createHttpgresDrizzle } from "../dist/index.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, "../../..");

const PG_HOST = process.env.HTTPGRES_TEST_PG_HOST || "127.0.0.1";
const PG_PORT = process.env.HTTPGRES_TEST_PG_PORT || "5432";
const GATEWAY_PORT = process.env.HTTPGRES_TEST_GATEWAY_PORT || "18082";
const ENDPOINT = `http://127.0.0.1:${GATEWAY_PORT}`;
const DATABASE_URL = `postgresql://httpgres_a:password_a@${PG_HOST}/db_a`;

const authors = pgTable("drizzle_orm_authors", {
  id: serial("id").primaryKey(),
  name: text("name").notNull(),
});

const books = pgTable("drizzle_orm_books", {
  id: serial("id").primaryKey(),
  title: text("title").notNull(),
  authorId: integer("author_id").notNull(),
});

let gateway;

async function waitHealthy(url, attempts = 40) {
  for (let i = 0; i < attempts; i++) {
    try {
      const res = await fetch(`${url}/health`);
      if (res.ok) return;
    } catch {
      // retry
    }
    await delay(250);
  }
  throw new Error("gateway did not become healthy");
}

test.before(async () => {
  const bin = path.join(root, "target/debug/httpgres");
  gateway = spawn(
    bin,
    [
      "--listen-addr",
      `127.0.0.1:${GATEWAY_PORT}`,
      "--upstream-host",
      PG_HOST,
      "--upstream-port",
      PG_PORT,
    ],
    { cwd: root, stdio: ["ignore", "pipe", "pipe"] },
  );
  await waitHealthy(ENDPOINT);

  const db = createHttpgresDrizzle(DATABASE_URL, { endpoint: ENDPOINT });
  await db.execute(sql`DROP TABLE IF EXISTS drizzle_orm_books`);
  await db.execute(sql`DROP TABLE IF EXISTS drizzle_orm_authors`);
  await db.execute(sql`
    CREATE TABLE drizzle_orm_authors (
      id SERIAL PRIMARY KEY,
      name TEXT NOT NULL
    )
  `);
  await db.execute(sql`
    CREATE TABLE drizzle_orm_books (
      id SERIAL PRIMARY KEY,
      title TEXT NOT NULL,
      author_id INT NOT NULL REFERENCES drizzle_orm_authors(id)
    )
  `);
});

test.after(async () => {
  if (gateway && !gateway.killed) {
    gateway.kill("SIGTERM");
    await once(gateway, "exit").catch(() => {});
  }
});

test("drizzle select / insert / update / delete CRUD", async () => {
  const db = createHttpgresDrizzle(DATABASE_URL, { endpoint: ENDPOINT });

  const [author] = await db
    .insert(authors)
    .values({ name: "Ada" })
    .returning();
  assert.equal(author.name, "Ada");
  assert.ok(author.id > 0);

  await db.insert(books).values({ title: "Notes", authorId: author.id });

  const listed = await db.select().from(authors).where(eq(authors.id, author.id));
  assert.equal(listed.length, 1);
  assert.equal(listed[0].name, "Ada");

  await db.update(authors).set({ name: "Ada Lovelace" }).where(eq(authors.id, author.id));
  const [updated] = await db.select().from(authors).where(eq(authors.id, author.id));
  assert.equal(updated.name, "Ada Lovelace");

  await db.delete(books).where(eq(books.authorId, author.id));
  await db.delete(authors).where(eq(authors.id, author.id));
  const after = await db.select().from(authors).where(eq(authors.id, author.id));
  assert.equal(after.length, 0);
});

test("drizzle atomic batch (HTTP transaction)", async () => {
  const db = createHttpgresDrizzle(DATABASE_URL, { endpoint: ENDPOINT });

  const [a] = await db.insert(authors).values({ name: "Batch Author" }).returning();

  const [, bookRows] = await db.batch([
    db.insert(books).values({ title: "Vol 1", authorId: a.id }),
    db.select().from(books).where(eq(books.authorId, a.id)),
  ]);

  assert.equal(bookRows.length, 1);
  assert.equal(bookRows[0].title, "Vol 1");
});

test("interactive db.transaction is unsupported over HTTP", async () => {
  const db = createHttpgresDrizzle(DATABASE_URL, { endpoint: ENDPOINT });
  await assert.rejects(
    () => db.transaction(async (tx) => tx.select().from(authors)),
    /No transactions support in neon-http driver/,
  );
});
