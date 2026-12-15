import asyncio

import httpx

from httpgres.transport import AsyncHttpTransport, HttpTransport, shape_result


def test_shaping_mixed_rows():
    raw = {
        "fields": [{"name": "n", "dataTypeID": "23"}, {"name": "ok", "dataTypeID": 16}],
        "rows": [["42", "t"], ["1"], {"n": 2}],
    }
    assert shape_result(raw).rows == [
        {"n": 42, "ok": True}, {"n": 1, "ok": None}, {"n": 2}
    ]
    assert raw["rows"][0][0] == "42"


def test_sync_and_async_diagnostics():
    def reply(request):
        return httpx.Response(200, json={"fields": [], "rows": []},
                              headers={"server-timing": "db;dur=1.25"})

    results = []
    uri = "postgres://user@localhost/db"
    with httpx.Client(transport=httpx.MockTransport(reply)) as client:
        HttpTransport(uri, client=client, on_diagnostics=results.append).execute("SELECT 1")

    async def run():
        async with httpx.AsyncClient(transport=httpx.MockTransport(reply)) as client:
            await AsyncHttpTransport(uri, client=client, on_diagnostics=results.append).execute("SELECT 1")

    asyncio.run(run())
    assert len(results) == 2
    assert all(d.server_timing_entries[0].dur_ms == 1.25 for d in results)


def test_read_groups_preserve_errors_and_endpoint():
    from httpgres.connection import AsyncConnection, Connection

    def reply(request):
        assert request.url.path == "/sql/reads"
        return httpx.Response(200, json={"results": [
            {"error": {"message": "division by zero", "code": "22012"}},
            {"fields": [{"name": "n", "dataTypeID": 23}], "rows": [["42"]]},
        ]})

    queries = [("SELECT 1/0", []), ("SELECT $1::int AS n", [42])]
    uri = "postgres://user@localhost/db"
    with httpx.Client(transport=httpx.MockTransport(reply)) as client:
        sync = Connection(HttpTransport(uri, client=client)).read_group(queries)

    async def run():
        async with httpx.AsyncClient(transport=httpx.MockTransport(reply)) as client:
            conn = AsyncConnection(AsyncHttpTransport(uri, client=client))
            return await conn.read_group(queries)

    for error, result in (sync, asyncio.run(run())):
        assert error.pgcode == "22012"
        assert result.rows == [{"n": 42}]
