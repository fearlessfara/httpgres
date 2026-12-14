# `httpgres` (Python)

Official HTTPgres **HTTP-mode** Python driver with DB-API 2.0 cursors, sync + async APIs, context managers, and atomic batch transactions.

## Install

```bash
# from the monorepo (not published to PyPI yet)
pip install -e "./drivers/python[dev]"
```

## Sync

```python
import httpgres

with httpgres.connect(
    "postgresql://user:pass@localhost/db",
    endpoint="http://127.0.0.1:8080",
) as conn:
    with conn.cursor() as cur:
        cur.execute("SELECT %s::int AS n", (123,))
        print(cur.fetchall())
    # Atomic multi-statement batch (one HTTP RTT):
    conn.execute_batch([
        ("INSERT INTO users(name) VALUES (%s)", ("Ada",)),
        ("SELECT id, name FROM users ORDER BY id", ()),
    ])
```

Reuse one connection across warm serverless invocations (httpx keep-alive). Do not open a new client per query. Optional `on_diagnostics=` reports client duration / `Server-Timing` without changing return types. `autoBatch` is deferred — see [docs/serverless.md](../../docs/serverless.md).

## Async

```python
import httpgres

async with await httpgres.connect_async(
    "postgresql://user:pass@localhost/db",
    endpoint="http://127.0.0.1:8080",
) as conn:
    async with conn.cursor() as cur:
        await cur.execute("SELECT $1::int AS n", (123,))
        print(await cur.fetchall())
```

## SQLAlchemy

```bash
pip install -e "./drivers/python[orm]"
```

```python
from sqlalchemy import create_engine, text
from sqlalchemy.pool import NullPool

engine = create_engine(
    "postgresql+httpgres://user:pass@localhost/db?endpoint=http://127.0.0.1:8080",
    isolation_level="AUTOCOMMIT",
    poolclass=NullPool,
)
with engine.connect() as conn:
    print(conn.execute(text("SELECT 1")).scalar())
```

See `integrations/sqlalchemy/README.md` and `docs/orm-compatibility.md` for relationship/transaction limits and Alembic notes.

## HTTP vs WebSocket

This package uses Neon-compatible `POST /sql` only. Interactive sessions, savepoints, server-side cursors, LISTEN/NOTIFY, and COPY require the WebSocket transport / TCP bridge — see [docs/websocket.md](../../docs/websocket.md).

The package metadata is PyPI-ready but **not published** until authorised.

## License

Apache-2.0
