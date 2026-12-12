import assert from "node:assert/strict";
import test from "node:test";
import { Client, neonConfig } from "@neondatabase/serverless";
import ws from "ws";

process.env.HTTPGRES_TEST_GATEWAY_PORT ||= "18192";

const {
  DATABASE_URL,
  spawnGateway,
  stopGateway,
  waitHealthy,
  WS_HOST,
} = await import("./harness.mjs");

let gateway;

test.before(async () => {
  gateway = spawnGateway();
  await waitHealthy();
  neonConfig.webSocketConstructor = ws;
  neonConfig.useSecureWebSocket = false;
  neonConfig.wsProxy = () => `${WS_HOST}/v2`;
  neonConfig.pipelineConnect = false;
  neonConfig.forceDisablePgSSL = true;
});

test.after(async () => {
  await stopGateway(gateway);
});

test("Neon WS: interactive commit / rollback / savepoint", async () => {
  const client = new Client(DATABASE_URL);
  await client.connect();
  try {
    await client.query(`
      DROP TABLE IF EXISTS app_emul_neon_ws_tx;
      CREATE TABLE app_emul_neon_ws_tx (id int primary key, v text)
    `);

    await client.query("BEGIN");
    await client.query("INSERT INTO app_emul_neon_ws_tx (id, v) VALUES ($1, $2)", [
      1,
      "ok",
    ]);
    await client.query("COMMIT");

    await client.query("BEGIN");
    await client.query("INSERT INTO app_emul_neon_ws_tx (id, v) VALUES ($1, $2)", [
      2,
      "nope",
    ]);
    await client.query("ROLLBACK");

    await client.query("BEGIN");
    await client.query("INSERT INTO app_emul_neon_ws_tx (id, v) VALUES ($1, $2)", [
      3,
      "keep",
    ]);
    await client.query("SAVEPOINT s1");
    await client.query("INSERT INTO app_emul_neon_ws_tx (id, v) VALUES ($1, $2)", [
      4,
      "drop",
    ]);
    await client.query("ROLLBACK TO SAVEPOINT s1");
    await client.query("COMMIT");

    const res = await client.query(
      "SELECT id FROM app_emul_neon_ws_tx ORDER BY id",
    );
    assert.deepEqual(
      res.rows.map((r) => r.id),
      [1, 3],
    );
  } finally {
    await client.end();
  }
});

test("Neon WS: disconnect rolls back open transaction", async () => {
  {
    const setup = new Client(DATABASE_URL);
    await setup.connect();
    try {
      await setup.query(`
        DROP TABLE IF EXISTS app_emul_neon_ws_disc;
        CREATE TABLE app_emul_neon_ws_disc (id int primary key)
      `);
    } finally {
      await setup.end();
    }
  }

  {
    const client = new Client(DATABASE_URL);
    await client.connect();
    await client.query("BEGIN");
    await client.query("INSERT INTO app_emul_neon_ws_disc (id) VALUES ($1)", [7]);
    // Abrupt close without COMMIT.
    client.end();
  }

  await new Promise((r) => setTimeout(r, 250));

  const verify = new Client(DATABASE_URL);
  await verify.connect();
  try {
    const res = await verify.query(
      "SELECT count(*)::int AS c FROM app_emul_neon_ws_disc",
    );
    assert.equal(res.rows[0].c, 0);
  } finally {
    await verify.end();
  }
});

test("Neon WS: CRUD", async () => {
  const client = new Client(DATABASE_URL);
  await client.connect();
  try {
    await client.query(`
      DROP TABLE IF EXISTS app_emul_neon_ws_crud;
      CREATE TABLE app_emul_neon_ws_crud (id int primary key, v text)
    `);
    await client.query("INSERT INTO app_emul_neon_ws_crud (id, v) VALUES ($1, $2)", [
      1,
      "a",
    ]);
    await client.query("UPDATE app_emul_neon_ws_crud SET v = $1 WHERE id = $2", [
      "b",
      1,
    ]);
    const res = await client.query(
      "SELECT v FROM app_emul_neon_ws_crud WHERE id = $1",
      [1],
    );
    assert.equal(res.rows[0].v, "b");
    await client.query("DELETE FROM app_emul_neon_ws_crud WHERE id = $1", [1]);
  } finally {
    await client.end();
  }
});
