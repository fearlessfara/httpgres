"""SQLAlchemy dialect for the HTTPgres HTTP driver.

Engine URL::

    postgresql+httpgres://user:password@localhost/dbname?endpoint=http://127.0.0.1:8080

HTTP mode is **stateless**: each statement (or ``execute_batch``) commits on the
server. Prefer ``isolation_level="AUTOCOMMIT"`` and ``NullPool``. Interactive
``BEGIN`` / ``ROLLBACK`` / savepoints require the WebSocket transport + bridge
(see draft PR #2 / ``docs/orm-compatibility.md``).
"""

from __future__ import annotations

from typing import Any, Optional
from urllib.parse import quote_plus, urlencode

from sqlalchemy.dialects.postgresql.base import PGDialect
from sqlalchemy.engine import URL
from sqlalchemy.pool import NullPool


def build_connection_string(
    user: Optional[str],
    password: Optional[str],
    host: Optional[str],
    port: Optional[int],
    database: Optional[str],
) -> str:
    user = user or "postgres"
    host = host or "localhost"
    database = database or "postgres"
    auth = quote_plus(user)
    if password is not None:
        auth = f"{auth}:{quote_plus(password)}"
    netloc = f"{auth}@{host}"
    if port:
        netloc = f"{netloc}:{int(port)}"
    return f"postgresql://{netloc}/{database}"


class HttpgresDialect(PGDialect):
    """PostgreSQL dialect backed by the ``httpgres`` DB-API HTTP driver."""

    name = "postgresql"
    driver = "httpgres"

    supports_statement_cache = True
    supports_native_decimal = False
    supports_sane_rowcount = True
    supports_sane_multi_rowcount = False
    default_paramstyle = "format"

    # Discourage session-scoped pooling; each checkout is just an HTTP client.
    poolclass = NullPool

    @classmethod
    def import_dbapi(cls):  # type: ignore[no-untyped-def]
        import httpgres as module

        return module

    def create_connect_args(self, url: URL):  # type: ignore[override]
        query = dict(url.query)
        endpoint = query.pop("endpoint", None)
        timeout = query.pop("timeout", None)

        # Remaining query keys are ignored for the Neon connection string;
        # endpoint is the HTTPgres-specific knob.
        connection_string = build_connection_string(
            url.username,
            url.password,
            url.host,
            url.port,
            url.database,
        )
        kwargs: dict[str, Any] = {}
        if endpoint is not None:
            kwargs["endpoint"] = endpoint
        if timeout is not None:
            kwargs["timeout"] = float(timeout)
        return ([connection_string], kwargs)

    def do_begin(self, dbapi_connection: Any) -> None:
        # HTTP: no interactive transaction. Statements auto-commit.
        return None

    def do_commit(self, dbapi_connection: Any) -> None:
        # Driver commit is already a no-op for HTTP single statements.
        dbapi_connection.commit()

    def do_rollback(self, dbapi_connection: Any) -> None:
        # Prior HTTP statements are already committed; do not raise into ORM.
        return None

    def do_savepoint(self, connection: Any, name: str) -> None:  # noqa: ARG002
        raise NotImplementedError(
            "Savepoints require HTTPgres WebSocket mode / TCP bridge"
        )

    def do_rollback_to_savepoint(self, connection: Any, name: str) -> None:  # noqa: ARG002
        raise NotImplementedError(
            "Savepoints require HTTPgres WebSocket mode / TCP bridge"
        )

    def do_release_savepoint(self, connection: Any, name: str) -> None:  # noqa: ARG002
        raise NotImplementedError(
            "Savepoints require HTTPgres WebSocket mode / TCP bridge"
        )

    def get_isolation_level_values(self, dbapi_conn: Any):  # noqa: ARG002
        return (
            "SERIALIZABLE",
            "READ UNCOMMITTED",
            "READ COMMITTED",
            "REPEATABLE READ",
            "AUTOCOMMIT",
        )

    def set_isolation_level(self, dbapi_connection: Any, level: str) -> None:
        # SET SESSION does not persist across stateless HTTP requests.
        dbapi_connection.autocommit = True

    def get_isolation_level(self, dbapi_connection: Any) -> str:  # noqa: ARG002
        return "AUTOCOMMIT"

    def get_default_isolation_level(self, dbapi_conn: Any) -> str:  # noqa: ARG002
        return "AUTOCOMMIT"

    def is_disconnect(self, e: Exception, connection: Any, cursor: Any) -> bool:  # noqa: ARG002
        from httpgres.errors import InterfaceError, OperationalError

        return isinstance(e, (InterfaceError, OperationalError))


dialect = HttpgresDialect


def create_engine_url(
    connection_string: str,
    *,
    endpoint: str,
    **query: str,
) -> str:
    """Build a ``postgresql+httpgres://…`` URL from a Postgres URL + endpoint.

    Example::

        from sqlalchemy import create_engine
        from httpgres.sqlalchemy import create_engine_url

        engine = create_engine(
            create_engine_url(
                "postgresql://user:pass@localhost/db",
                endpoint="http://127.0.0.1:8080",
            ),
            isolation_level="AUTOCOMMIT",
        )
    """
    from urllib.parse import urlparse, urlunparse

    parsed = urlparse(connection_string)
    # Force dialect+driver scheme
    netloc = parsed.netloc
    path = parsed.path
    q = {"endpoint": endpoint, **query}
    return urlunparse(
        ("postgresql+httpgres", netloc, path, "", urlencode(q), "")
    )
