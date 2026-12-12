import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { neon, neonConfig } from "@neondatabase/serverless";

process.env.HTTPGRES_TEST_GATEWAY_PORT ||= "18191";

const {
  DATABASE_URL,
  ENDPOINT,
  spawnGateway,
  stopGateway,
  waitHealthy,
} = await import("./harness.mjs");

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const sqlDir = path.resolve(__dirname, "../sql");

let gateway;

test.before(async () => {
  gateway = spawnGateway();
  await waitHealthy();
  neonConfig.fetchEndpoint = `${ENDPOINT}/sql`;
});

test.after(async () => {
  await stopGateway(gateway);
});

test("Neon HTTP: migrate + seed + query", async () => {
  const sql = neon(DATABASE_URL);
  const schema = readFileSync(path.join(sqlDir, "001_schema.sql"), "utf8");
  const seed = readFileSync(path.join(sqlDir, "002_seed.sql"), "utf8");

  for (const stmt of schema
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean)) {
    await sql.query(stmt);
  }
  for (const stmt of seed
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean)) {
    await sql.query(stmt);
  }

  const rows = await sql`
    SELECT p.sku, o.qty
    FROM app_emul_orders o
    JOIN app_emul_products p ON p.id = o.product_id
    ORDER BY p.sku
  `;
  assert.equal(rows.length, 1);
  assert.equal(rows[0].sku, "SKU-1");
  assert.equal(rows[0].qty, 2);
});

test("Neon HTTP: CRUD", async () => {
  const sql = neon(DATABASE_URL);
  await sql`CREATE TABLE IF NOT EXISTS app_emul_neon_crud (id int primary key, v text)`;
  await sql`DELETE FROM app_emul_neon_crud`;
  await sql`INSERT INTO app_emul_neon_crud (id, v) VALUES (${1}, ${"c"})`;
  await sql`UPDATE app_emul_neon_crud SET v = ${"u"} WHERE id = ${1}`;
  const rows = await sql`SELECT v FROM app_emul_neon_crud WHERE id = ${1}`;
  assert.equal(rows[0].v, "u");
  await sql`DELETE FROM app_emul_neon_crud WHERE id = ${1}`;
  const after = await sql`SELECT count(*)::int AS c FROM app_emul_neon_crud`;
  assert.equal(after[0].c, 0);
});

test("Neon HTTP: warm-pool wrong password rejected", async () => {
  const good = neon(DATABASE_URL);
  await good`SELECT 1`;
  const bad = neon(`postgresql://httpgres_a:wrong@${process.env.HTTPGRES_TEST_PG_HOST || "127.0.0.1"}/db_a`);
  await assert.rejects(() => bad`SELECT 1`);
  await good`SELECT 2`;
});
