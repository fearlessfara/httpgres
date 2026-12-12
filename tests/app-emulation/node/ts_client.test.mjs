import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

import { httpgres } from "@httpgres/client";

process.env.HTTPGRES_TEST_GATEWAY_PORT ||= "18193";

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
});

test.after(async () => {
  await stopGateway(gateway);
});

test("official TS client: migrate + seed + query", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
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
    SELECT count(*)::int AS c FROM app_emul_products
  `;
  assert.equal(rows[0].c, 2);
});

test("official TS client: CRUD + atomic batch", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  await sql`CREATE TABLE IF NOT EXISTS app_emul_ts_crud (id int primary key, v text)`;
  await sql`DELETE FROM app_emul_ts_crud`;

  await sql`INSERT INTO app_emul_ts_crud (id, v) VALUES (${1}, ${"x"})`;
  await sql`UPDATE app_emul_ts_crud SET v = ${"y"} WHERE id = ${1}`;
  const rows = await sql`SELECT v FROM app_emul_ts_crud WHERE id = ${1}`;
  assert.equal(rows[0].v, "y");

  await sql`DELETE FROM app_emul_ts_crud`;
  const [, listed] = await sql.transaction([
    sql`INSERT INTO app_emul_ts_crud (id, v) VALUES (${10}, ${"batch"})`,
    sql`SELECT id, v FROM app_emul_ts_crud ORDER BY id`,
  ]);
  assert.equal(listed[0].id, 10);
  assert.equal(listed[0].v, "batch");
});
