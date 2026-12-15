import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";

import { httpgres, HttpgresError } from "../dist/index.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, "../../..");

const PG_HOST = process.env.HTTPGRES_TEST_PG_HOST || "127.0.0.1";
const PG_PORT = process.env.HTTPGRES_TEST_PG_PORT || "5432";
const GATEWAY_PORT = process.env.HTTPGRES_TEST_GATEWAY_PORT || "18080";
const ENDPOINT = `http://127.0.0.1:${GATEWAY_PORT}`;
const DATABASE_URL = `postgresql://httpgres_a:password_a@${PG_HOST}/db_a`;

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
  gateway.stderr.on("data", () => {});
  await waitHealthy(ENDPOINT);
});

test.after(async () => {
  if (gateway && !gateway.killed) {
    gateway.kill("SIGTERM");
    await once(gateway, "exit").catch(() => {});
  }
});

test("tagged template params", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  const rows = await sql`SELECT ${42}::int AS n, ${"hi"}::text AS t`;
  assert.equal(rows[0].n, 42);
  assert.equal(rows[0].t, "hi");
});

test("query placeholders + fullResults + AbortSignal", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  const result = await sql.query("SELECT $1::int AS n", [7], {
    fullResults: true,
    signal: AbortSignal.timeout(10_000),
  });
  assert.equal(result.command, "SELECT");
  assert.equal(result.rows[0].n, 7);
  assert.ok(Array.isArray(result.fields));
});

test("atomic transaction batch", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  await sql`CREATE TABLE IF NOT EXISTS ts_client_batch(id int primary key)`;
  await sql`TRUNCATE ts_client_batch`;
  const [_, listed] = await sql.transaction([
    sql`INSERT INTO ts_client_batch(id) VALUES (${1})`,
    sql`SELECT id FROM ts_client_batch ORDER BY id`,
  ]);
  assert.equal(listed[0].id, 1);
});

test("structured SQLSTATE error", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  await assert.rejects(
    () => Promise.resolve(sql`SELECT * FROM definitely_missing_table_ts`),
    (err) => {
      assert.ok(err instanceof HttpgresError);
      assert.equal(err.code, "42P01");
      return true;
    },
  );
});

test("abort cancels in-flight request", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(
    () =>
      Promise.resolve(
        sql.query("SELECT 1", [], {
          signal: controller.signal,
        }),
      ),
    (err) => err instanceof HttpgresError,
  );
});

test("grouped reads isolate SQL errors and use read-only transactions", async () => {
  const sql = httpgres(DATABASE_URL, { endpoint: ENDPOINT });
  const read = sql.readGroup();
  const [a, b, c] = await Promise.allSettled([
    read("SELECT $1::int AS n", [7]),
    read("SELECT 1/0"),
    read("SHOW transaction_read_only"),
  ]);
  assert.deepEqual(a.value, [{ n: 7 }]);
  assert.equal(b.reason.code, "22012");
  assert.deepEqual(c.value, [{ transaction_read_only: "on" }]);
  assert.deepEqual(await sql`SELECT 1 AS n`, [{ n: 1 }]);
});

test("WebSocket pool reuses a backend after transactional rollback", {
  skip: typeof WebSocket === "undefined",
}, async () => {
  const { createPool, transaction } = await import("../dist/ws.js");
  const pool = createPool({
    connectionString: DATABASE_URL,
    endpoint: `ws://127.0.0.1:${GATEWAY_PORT}/v2`,
    max: 1,
    webSocketConstructor: WebSocket,
  });
  try {
    const pid = async client => (await client.query("SELECT pg_backend_pid() AS pid")).rows[0].pid;
    const original = await transaction(pool, pid);
    await assert.rejects(transaction(pool, c => c.query("SELECT 1/0")), { code: "22012" });
    assert.equal(await transaction(pool, pid), original);
  } finally {
    await pool.end();
  }
});
