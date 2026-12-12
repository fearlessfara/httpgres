"""Alembic discrete DDL migration over HTTPgres HTTP dialect."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

from sqlalchemy import create_engine, text
from sqlalchemy.pool import NullPool

from conftest import ENGINE_URL, ROOT

HERE = Path(__file__).resolve().parent


def test_alembic_upgrade_seed_query(gateway):
    env = os.environ.copy()
    env["HTTPGRES_ALEMBIC_URL"] = ENGINE_URL
    # Ensure drivers package is importable.
    env["PYTHONPATH"] = os.pathsep.join(
        [
            str(ROOT / "drivers" / "python" / "src"),
            env.get("PYTHONPATH", ""),
        ]
    )

    # Clean prior alembic version table if present (idempotent re-runs).
    engine = create_engine(
        ENGINE_URL, isolation_level="AUTOCOMMIT", poolclass=NullPool
    )
    with engine.connect() as conn:
        conn.execute(text("DROP TABLE IF EXISTS alembic_version"))
        conn.execute(text("DROP TABLE IF EXISTS app_emul_alembic_items"))
    engine.dispose()

    subprocess.check_call(
        [sys.executable, "-m", "alembic", "upgrade", "head"],
        cwd=HERE,
        env=env,
    )

    engine = create_engine(
        ENGINE_URL, isolation_level="AUTOCOMMIT", poolclass=NullPool
    )
    with engine.connect() as conn:
        conn.execute(
            text(
                "INSERT INTO app_emul_alembic_items (name, qty) VALUES (:n, :q)"
            ),
            {"n": "bolt", "q": 5},
        )
        row = conn.execute(
            text(
                "SELECT name, qty FROM app_emul_alembic_items WHERE name = :n"
            ),
            {"n": "bolt"},
        ).one()
        assert row == ("bolt", 5)

        ver = conn.execute(text("SELECT version_num FROM alembic_version")).scalar()
        assert ver == "20261212_0001"
    engine.dispose()
