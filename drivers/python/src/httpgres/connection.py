"""Connection factories and DB-API connection objects."""

from __future__ import annotations

from typing import Any, Optional

from .cursor import AsyncCursor, Cursor
from .errors import DatabaseError, InterfaceError, NotSupportedError
from .transport import AsyncHttpTransport, HttpTransport, QueryResult


def connect(
    connection_string: str,
    *,
    endpoint: Optional[str] = None,
    timeout: float = 30.0,
    on_diagnostics: Optional[Any] = None,
) -> "Connection":
    """Open a sync HTTP connection. Reuse across warm invocations (keep-alive)."""
    transport = HttpTransport(
        connection_string=connection_string,
        endpoint=endpoint,
        timeout=timeout,
        on_diagnostics=on_diagnostics,
    )
    return Connection(transport)


async def connect_async(
    connection_string: str,
    *,
    endpoint: Optional[str] = None,
    timeout: float = 30.0,
    on_diagnostics: Optional[Any] = None,
) -> "AsyncConnection":
    """Open an async HTTP connection. Reuse across warm invocations (keep-alive)."""
    transport = AsyncHttpTransport(
        connection_string=connection_string,
        endpoint=endpoint,
        timeout=timeout,
        on_diagnostics=on_diagnostics,
    )
    return AsyncConnection(transport)


class Connection:
    """Stateless HTTP connection. ``commit``/``rollback`` are no-ops for
    single-statement HTTP queries; use ``cursor().execute_batch`` for atomic
    multi-statement transactions.
    """

    def __init__(self, transport: HttpTransport) -> None:
        self._transport = transport
        self.closed = False
        self.autocommit = True

    def cursor(self) -> Cursor:
        self._ensure_open()
        return Cursor(self)

    def commit(self) -> None:
        # HTTP mode: each statement / batch is already committed server-side.
        self._ensure_open()

    def rollback(self) -> None:
        raise NotSupportedError(
            "Interactive rollback is not available over HTTP; "
            "use atomic execute_batch() or the future WebSocket driver"
        )

    def close(self) -> None:
        if not self.closed:
            self._transport.close()
            self.closed = True

    def __enter__(self) -> "Connection":
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    def read_group(self, statements: list[tuple[str, Any]]) -> list[QueryResult | DatabaseError]:
        """Independent reads using PostgreSQL $1 placeholders. Errors are returned per item."""
        self._ensure_open()
        return self._transport.read_group(statements)

    def execute_batch(
        self,
        statements: list[tuple[str, Any]],
        **kwargs: Any,
    ) -> list[Any]:
        with self.cursor() as cur:
            return cur.execute_batch(statements, **kwargs)

    def _ensure_open(self) -> None:
        if self.closed:
            raise InterfaceError("connection is closed")


class AsyncConnection:
    def __init__(self, transport: AsyncHttpTransport) -> None:
        self._transport = transport
        self.closed = False
        self.autocommit = True

    def cursor(self) -> AsyncCursor:
        self._ensure_open()
        return AsyncCursor(self)

    async def commit(self) -> None:
        self._ensure_open()

    async def rollback(self) -> None:
        raise NotSupportedError(
            "Interactive rollback is not available over HTTP; "
            "use atomic execute_batch() or the future WebSocket driver"
        )

    async def close(self) -> None:
        if not self.closed:
            await self._transport.aclose()
            self.closed = True

    async def __aenter__(self) -> "AsyncConnection":
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()

    async def read_group(self, statements: list[tuple[str, Any]]) -> list[QueryResult | DatabaseError]:
        """Independent reads using PostgreSQL $1 placeholders. Errors are returned per item."""
        self._ensure_open()
        return await self._transport.read_group(statements)

    async def execute_batch(
        self,
        statements: list[tuple[str, Any]],
        **kwargs: Any,
    ) -> list[Any]:
        cur = self.cursor()
        try:
            return await cur.execute_batch(statements, **kwargs)
        finally:
            await cur.close()

    def _ensure_open(self) -> None:
        if self.closed:
            raise InterfaceError("connection is closed")
