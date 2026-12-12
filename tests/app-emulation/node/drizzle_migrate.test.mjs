import assert from "node:assert/strict";
import test from "node:test";
import { integer, pgTable, serial, text } from "drizzle-orm/pg-core";
import { eq, sql } from "drizzle-orm";

import { createHttpgresDrizzle } from "@httpgres/drizzle";

process.env.HTTPGRES_TEST_GATEWAY_PORT ||= "18194";

const {
  DATABASE_URL,
  ENDPOINT,
  spawnGateway,
  stopGateway,
  waitHealthy,
} = await import("./harness.mjs");

const products = pgTable("app_emul_drizzle_products", {
  id: serial("id").primaryKey(),
  sku: text("sku").notNull(),
  name: text("name").notNull(),
  priceCents: integer("price_cents").notNull(),
});

let gateway;

test.before(async () => {
  gateway = spawnGateway();
  await waitHealthy();
});

test.after(async () => {
  await stopGateway(gateway);
});

test("Drizzle: migrate (DDL) + seed + query + CRUD", async () => {
  const db = createHttpgresDrizzle(DATABASE_URL, { endpoint: ENDPOINT });

  // Feasible HTTP "migration": discrete DDL (drizzle-kit interactive txn needs WS).
  await db.execute(sql`DROP TABLE IF EXISTS app_emul_drizzle_products`);
  await db.execute(sql`
    CREATE TABLE app_emul_drizzle_products (
      id SERIAL PRIMARY KEY,
      sku TEXT NOT NULL UNIQUE,
      name TEXT NOT NULL,
      price_cents INT NOT NULL
    )
  `);

  // Seed via ORM insert.
  await db.insert(products).values([
    { sku: "D-1", name: "Drizzle Widget", priceCents: 500 },
    { sku: "D-2", name: "Drizzle Gadget", priceCents: 750 },
  ]);

  const listed = await db.select().from(products).orderBy(products.sku);
  assert.equal(listed.length, 2);
  assert.equal(listed[0].name, "Drizzle Widget");

  await db
    .update(products)
    .set({ name: "Drizzle Widget v2" })
    .where(eq(products.sku, "D-1"));
  const [updated] = await db
    .select()
    .from(products)
    .where(eq(products.sku, "D-1"));
  assert.equal(updated.name, "Drizzle Widget v2");

  await db.delete(products).where(eq(products.sku, "D-2"));
  const after = await db.select().from(products);
  assert.equal(after.length, 1);
});
