"""Official Python client app-emulation: migrate/seed/query + CRUD."""

from __future__ import annotations

from pathlib import Path

import httpgres

from conftest import DATABASE_URL

SQL_DIR = Path(__file__).resolve().parents[1] / "sql"


def _run_sql_file(cur, path: Path) -> None:
    text = path.read_text()
    for stmt in (s.strip() for s in text.split(";")):
        if stmt:
            cur.execute(stmt)


def test_migrate_seed_query(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            _run_sql_file(cur, SQL_DIR / "001_schema.sql")
            _run_sql_file(cur, SQL_DIR / "002_seed.sql")
            cur.execute(
                """
                SELECT p.sku, o.qty
                FROM app_emul_orders o
                JOIN app_emul_products p ON p.id = o.product_id
                ORDER BY p.sku
                """
            )
            rows = cur.fetchall()
            assert rows == [("SKU-1", 2)]


def test_crud_and_batch(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            cur.execute(
                "CREATE TABLE IF NOT EXISTS app_emul_py_crud (id int primary key, v text)"
            )
            cur.execute("DELETE FROM app_emul_py_crud")
            cur.execute(
                "INSERT INTO app_emul_py_crud (id, v) VALUES (%s, %s)", (1, "c")
            )
            cur.execute(
                "UPDATE app_emul_py_crud SET v = %s WHERE id = %s", ("u", 1)
            )
            cur.execute("SELECT v FROM app_emul_py_crud WHERE id = %s", (1,))
            assert cur.fetchone() == ("u",)
            cur.execute("DELETE FROM app_emul_py_crud WHERE id = %s", (1,))

            results = cur.execute_batch(
                [
                    ("INSERT INTO app_emul_py_crud (id, v) VALUES (%s, %s)", (2, "b")),
                    ("SELECT id, v FROM app_emul_py_crud ORDER BY id", None),
                ]
            )
            assert len(results) == 2
            assert cur.fetchall() == [(2, "b")]


def test_warm_pool_wrong_password(gateway):
    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            cur.execute("SELECT 1")

    bad_url = DATABASE_URL.replace("password_a", "wrong-password")
    with httpgres.connect(bad_url, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            try:
                cur.execute("SELECT 1")
                raised = False
            except httpgres.Error:
                raised = True
    assert raised

    with httpgres.connect(DATABASE_URL, endpoint=gateway) as conn:
        with conn.cursor() as cur:
            cur.execute("SELECT 2")
            assert cur.fetchone()[0] == 2
