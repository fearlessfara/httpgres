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
