"""Integration tests for the Python httpgres driver against a live gateway."""

from __future__ import annotations

import os
import subprocess
import time
from pathlib import Path

import httpx
import pytest

import httpgres

ROOT = Path(__file__).resolve().parents[3]
PG_HOST = os.environ.get("HTTPGRES_TEST_PG_HOST", "127.0.0.1")
PG_PORT = os.environ.get("HTTPGRES_TEST_PG_PORT", "5432")
GATEWAY_PORT = os.environ.get("HTTPGRES_TEST_GATEWAY_PORT", "18081")
ENDPOINT = f"http://127.0.0.1:{GATEWAY_PORT}"
DATABASE_URL = f"postgresql://httpgres_a:password_a@{PG_HOST}/db_a"


@pytest.fixture(scope="session")
def gateway():
    bin_path = ROOT / "target" / "debug" / "httpgres"
    if not bin_path.exists():
        subprocess.check_call(["cargo", "build", "-p", "httpgres"], cwd=ROOT)
    proc = subprocess.Popen(
        [
            str(bin_path),
            "--listen-addr",
            f"127.0.0.1:{GATEWAY_PORT}",
            "--upstream-host",
            PG_HOST,
            "--upstream-port",
            PG_PORT,
        ],
        cwd=ROOT,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        for _ in range(40):
            try:
                r = httpx.get(f"{ENDPOINT}/health", timeout=0.5)
                if r.status_code == 200:
                    break
            except httpx.HTTPError:
                time.sleep(0.25)
        else:
            raise RuntimeError("gateway failed to start")
        yield ENDPOINT
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


def test_sync_select_and_params(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            cur.execute("SELECT %s::int AS n, %s::text AS t", (42, "hello"))
            assert cur.fetchone() == (42, "hello")
            assert cur.description[0][0] == "n"


def test_sync_batch_transaction(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            cur.execute(
                "CREATE TABLE IF NOT EXISTS py_client_batch(id int primary key)"
            )
            cur.execute("TRUNCATE py_client_batch")
            results = cur.execute_batch(
                [
                    ("INSERT INTO py_client_batch(id) VALUES (%s)", (1,)),
                    ("INSERT INTO py_client_batch(id) VALUES (%s)", (2,)),
                    ("SELECT id FROM py_client_batch ORDER BY id", None),
                ]
            )
            assert len(results) == 3
            rows = cur.fetchall()
            assert rows == [(1,), (2,)]


def test_sqlstate_error(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            with pytest.raises(httpgres.ProgrammingError) as exc:
                cur.execute("SELECT * FROM definitely_missing_table_py")
            assert exc.value.code == "42P01"


@pytest.mark.asyncio
async def test_async_select(gateway):
    async with await httpgres.connect_async(DATABASE_URL, endpoint=gateway) as conn:
        async with conn.cursor() as cur:
            await cur.execute("SELECT $1::int AS n", (9,))
            assert await cur.fetchone() == (9,)


def test_rollback_not_supported(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with pytest.raises(httpgres.NotSupportedError):
            conn.rollback()


def test_parse_server_timing_unit():
    entries = httpgres.parse_server_timing(
        "pool;dur=0.012, db;dur=0.755, encode;dur=0.021"
    )
    assert [e.name for e in entries] == ["pool", "db", "encode"]
    assert entries[0].dur_ms == pytest.approx(0.012)
    assert entries[1].dur_ms == pytest.approx(0.755)


def test_diagnostics_hook(gateway):
    seen = []

    def on_diag(d):
        seen.append(d)

    with httpgres.connect(
        DATABASE_URL, endpoint=gateway, on_diagnostics=on_diag
    ) as conn:
        with conn.cursor() as cur:
            cur.execute("SELECT 1::int AS n")
            assert cur.fetchone() == (1,)
    assert seen
    assert seen[0].client_duration_ms >= 0
    assert seen[0].response_bytes > 0
