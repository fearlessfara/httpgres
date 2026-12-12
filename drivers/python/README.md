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
```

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

## HTTP vs WebSocket

This package uses Neon-compatible `POST /sql` only. Interactive sessions, savepoints, cursors server-side, LISTEN/NOTIFY, and COPY require the future WebSocket transport / TCP bridge.

## License

Apache-2.0
