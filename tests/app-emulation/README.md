# App-emulation integration tests

End-to-end scenarios that emulate a real application talking to PostgreSQL
through HTTPgres (spec §18). **Real Postgres only — no mocks.**

## Coverage

| Scenario | Where |
|----------|--------|
| SQL migrate → seed → query | Rust `app_emulation`, Neon HTTP, TS/Python clients |
| Drizzle discrete DDL migrate + seed + CRUD | `node/drizzle_migrate.test.mjs` |
| Alembic discrete DDL upgrade + seed + query | `python/test_alembic.py` |
| Multi-step txn: commit / rollback / savepoints | Rust WS/bridge, Neon WS |
| Disconnect rolls back open txn | Rust WS/bridge, Neon WS |
| CRUD (HTTP Neon, official TS/Python, WS/bridge) | Node + Python + Rust |
| Auth isolation / warm-pool wrong password | Rust + Neon HTTP + Python |

Interactive Alembic/Drizzle migration *transactions* require WebSocket + bridge;
HTTP covers feasible discrete AUTOCOMMIT DDL.

## Run locally

```bash
# Postgres roles from examples/docker-compose/init.sql
cargo build -p httpgres
cargo test -p httpgres-integration --test app_emulation -- --test-threads=1

cd tests/app-emulation
npm install && npm test

cd python
python -m pip install -e "../../../drivers/python[orm,dev]"
python -m pytest -q
```

Node files each call `createGatewayHarness(<unique port>)` so parallel
`node --test` workers do not share one listen address.

