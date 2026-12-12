# SQLAlchemy + HTTPgres

First-class dialect: `postgresql+httpgres://` (package `httpgres`, module `httpgres.sqlalchemy`).

## Status: verified (HTTP, AUTOCOMMIT)

| Capability | HTTP status |
|------------|-------------|
| Core CRUD (`insert` / `select` / `update` / `delete`) | Verified |
| ORM mapped classes + simple relationships (lazy / separate SELECTs) | Verified |
| `Session` with `isolation_level="AUTOCOMMIT"` | Verified |
| Atomic multi-statement `session.begin()` semantics | **Unsupported** — each statement commits; use `cursor.execute_batch` or WebSocket |
| Savepoints | Unsupported (needs WebSocket / bridge) |
| Schema reflection (`inspect(engine)`) | Partial — discrete catalog queries work when issued |
| Alembic migrations | Partial — see below |

## Engine URL

```python
from sqlalchemy import create_engine
from sqlalchemy.pool import NullPool

engine = create_engine(
    "postgresql+httpgres://httpgres_a:password_a@localhost/db_a"
    "?endpoint=http://127.0.0.1:8080",
    isolation_level="AUTOCOMMIT",
    poolclass=NullPool,
)
```

Helper:

```python
from httpgres.sqlalchemy import create_engine_url
from sqlalchemy import create_engine

engine = create_engine(
    create_engine_url(
        "postgresql://httpgres_a:password_a@localhost/db_a",
        endpoint="http://127.0.0.1:8080",
    ),
    isolation_level="AUTOCOMMIT",
)
```

Install:

```bash
cd drivers/python
pip install -e ".[orm]"
```

## Alembic

Alembic can drive **discrete DDL** statements through this dialect when the
env/`create_engine` uses `isolation_level="AUTOCOMMIT"` (same as the app).

What works today:

- `op.execute("…")` / single-statement upgrade steps over HTTP.
- Autogenerate against a reflected schema *in principle* (catalog SELECTs).

What does **not** work over HTTP:

- Transactional migration batches that rely on `BEGIN` / `ROLLBACK` of multiple DDL/DML steps as one unit.
- Savepoints used by some Alembic branch/merge flows.

For production migration runners that need interactive transactions, use:

1. Direct Postgres, or
2. HTTPgres WebSocket + TCP bridge (draft PR #2: `cursor/httpgres-websocket-bridge-8580`) with a normal `postgresql+psycopg` URL to the bridge.

## Tests

```bash
cargo build -p httpgres
cd drivers/python && pip install -e ".[orm,dev]"
cd ../../integrations/sqlalchemy && python -m pytest -q
```
