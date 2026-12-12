"""Shared fixtures: live Postgres + spawned HTTPgres gateway."""

from __future__ import annotations

import os
import subprocess
import time
from pathlib import Path

import httpx
import pytest
from sqlalchemy import create_engine
from sqlalchemy.pool import NullPool

ROOT = Path(__file__).resolve().parents[2]
PG_HOST = os.environ.get("HTTPGRES_TEST_PG_HOST", "127.0.0.1")
PG_PORT = os.environ.get("HTTPGRES_TEST_PG_PORT", "5432")
GATEWAY_PORT = os.environ.get("HTTPGRES_TEST_GATEWAY_PORT", "18083")
ENDPOINT = f"http://127.0.0.1:{GATEWAY_PORT}"
DATABASE_URL = f"postgresql://httpgres_a:password_a@{PG_HOST}/db_a"
ENGINE_URL = (
    f"postgresql+httpgres://httpgres_a:password_a@{PG_HOST}/db_a"
    f"?endpoint={ENDPOINT}"
)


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


@pytest.fixture(scope="session")
def engine(gateway):
    eng = create_engine(
        ENGINE_URL,
        isolation_level="AUTOCOMMIT",
        poolclass=NullPool,
    )
    yield eng
    eng.dispose()
