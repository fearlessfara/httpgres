import assert from 'node:assert/strict';
import { test, before } from 'node:test';
import { Client, neonConfig } from '@neondatabase/serverless';
import ws from 'ws';

const gatewayHost = process.env.HTTPGRES_WS_HOST || '127.0.0.1:8080';
const databaseUrl =
  process.env.DATABASE_URL ||
  'postgresql://httpgres_a:password_a@127.0.0.1/db_a';

before(() => {
  neonConfig.webSocketConstructor = ws;
  neonConfig.useSecureWebSocket = false;
  neonConfig.wsProxy = () => `${gatewayHost}/v2`;
  // SCRAM is the default on modern Postgres; disable password pipelining.
  neonConfig.pipelineConnect = false;
  neonConfig.forceDisablePgSSL = true;
});

test('Neon Client over WebSocket: select', async () => {
  const client = new Client(databaseUrl);
  await client.connect();
  try {
    const res = await client.query('SELECT $1::int AS n', [42]);
    assert.equal(res.rows[0].n, 42);
  } finally {
    await client.end();
  }
});

test('Neon Client over WebSocket: interactive transaction', async () => {
  const client = new Client(databaseUrl);
  await client.connect();
  try {
    await client.query('BEGIN');
    await client.query('CREATE TEMP TABLE neon_ws_tx(id int primary key)');
    await client.query('INSERT INTO neon_ws_tx(id) VALUES ($1)', [1]);
    const res = await client.query('SELECT id FROM neon_ws_tx');
    assert.deepEqual(
      res.rows.map((r) => r.id),
      [1],
    );
    await client.query('COMMIT');
  } finally {
    await client.end();
  }
});
