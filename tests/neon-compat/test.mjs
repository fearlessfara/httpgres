import assert from 'node:assert/strict';
import { test, before } from 'node:test';
import { neon, neonConfig } from '@neondatabase/serverless';

const endpoint = process.env.HTTPGRES_URL || 'http://127.0.0.1:8080/sql';
const databaseUrl =
  process.env.DATABASE_URL ||
  'postgresql://httpgres_a:password_a@127.0.0.1/db_a';

before(() => {
  neonConfig.fetchEndpoint = endpoint;
});

test('tagged template select', async () => {
  const sql = neon(databaseUrl);
  const rows = await sql`SELECT ${42}::int AS n, ${'hello'}::text AS t`;
  assert.equal(rows.length, 1);
  assert.equal(rows[0].n, 42);
  assert.equal(rows[0].t, 'hello');
});

test('query() with placeholders', async () => {
  const sql = neon(databaseUrl);
  const rows = await sql.query('SELECT $1::int AS n', [7]);
  assert.equal(rows[0].n, 7);
});

test('fullResults metadata', async () => {
  const sql = neon(databaseUrl, { fullResults: true });
  const result = await sql`SELECT ${1}::int AS id`;
  assert.equal(result.command, 'SELECT');
  assert.equal(result.rowCount, 1);
  assert.equal(result.fields[0].name, 'id');
  assert.equal(typeof result.fields[0].dataTypeID, 'number');
  assert.equal(result.rows[0].id, 1);
});

test('atomic transaction batch', async () => {
  const sql = neon(databaseUrl);
  await sql`CREATE TABLE IF NOT EXISTS neon_batch (id int primary key)`;
  await sql`DELETE FROM neon_batch`;

  const [insert1, insert2, selected] = await sql.transaction([
    sql`INSERT INTO neon_batch (id) VALUES (${1})`,
    sql`INSERT INTO neon_batch (id) VALUES (${2})`,
    sql`SELECT id FROM neon_batch ORDER BY id`,
  ]);

  assert.ok(insert1);
  assert.ok(insert2);
  assert.deepEqual(
    selected.map((r) => r.id),
    [1, 2],
  );
});

test('batch rolls back on error', async () => {
  const sql = neon(databaseUrl);
  await sql`CREATE TABLE IF NOT EXISTS neon_batch_rb (id int primary key)`;
  await sql`DELETE FROM neon_batch_rb`;

  await assert.rejects(
    () =>
      sql.transaction([
        sql`INSERT INTO neon_batch_rb (id) VALUES (${1})`,
        sql`INSERT INTO neon_batch_rb (id) VALUES (${1})`,
      ]),
  );

  const rows = await sql`SELECT count(*)::int AS c FROM neon_batch_rb`;
  assert.equal(rows[0].c, 0);
});

test('wrong password is rejected', async () => {
  const sql = neon('postgresql://httpgres_a:wrong@127.0.0.1/db_a');
  await assert.rejects(() => sql`SELECT 1`);
});
