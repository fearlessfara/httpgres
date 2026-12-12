"""DB-API 2.0 cursor abstractions (sync + async)."""

from __future__ import annotations

from typing import Any, Iterable, Mapping, Optional, Sequence

from .errors import InterfaceError
from .transport import (
    AsyncHttpTransport,
    HttpTransport,
    QueryResult,
    convert_format_params,
)


class Cursor:
    arraysize = 1

    def __init__(self, connection: "Connection") -> None:  # noqa: F821
        self.connection = connection
        self._transport: HttpTransport = connection._transport
        self._rows: list[tuple[Any, ...]] = []
        self._description: Optional[list[tuple]] = None
        self._rowcount = -1
        self._closed = False
        self._index = 0

    @property
    def description(self) -> Optional[list[tuple]]:
        return self._description

    @property
    def rowcount(self) -> int:
        return self._rowcount

    def close(self) -> None:
        self._closed = True

    def __enter__(self) -> "Cursor":
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    def execute(
        self,
        operation: str,
        parameters: Optional[Sequence[Any] | Mapping[str, Any]] = None,
    ) -> "Cursor":
        self._ensure_open()
        query, params = convert_format_params(operation, parameters)
        result = self._transport.execute(query, params)
        self._load(result)
        return self

    def executemany(
        self,
        operation: str,
        seq_of_parameters: Iterable[Sequence[Any] | Mapping[str, Any]],
    ) -> "Cursor":
        self._ensure_open()
        batch: list[tuple[str, Sequence[Any]]] = []
        for parameters in seq_of_parameters:
            query, params = convert_format_params(operation, parameters)
            batch.append((query, params))
        if not batch:
            self._rows = []
            self._rowcount = 0
            self._description = None
            return self
        results = self._transport.execute_batch(batch)
        # Keep last result visible like many DB-API drivers.
        self._load(results[-1])
        self._rowcount = sum(r.row_count or 0 for r in results)
        return self

    def execute_batch(
        self,
        statements: Sequence[tuple[str, Sequence[Any] | Mapping[str, Any] | None]],
        *,
        isolation_level: str | None = None,
        read_only: bool | None = None,
        deferrable: bool | None = None,
    ) -> list[QueryResult]:
        """Atomic multi-statement transaction (HTTPgres HTTP batch)."""
        self._ensure_open()
        batch: list[tuple[str, Sequence[Any]]] = []
        for operation, parameters in statements:
            query, params = convert_format_params(operation, parameters)
            batch.append((query, params))
        results = self._transport.execute_batch(
            batch,
            isolation_level=isolation_level,
            read_only=read_only,
            deferrable=deferrable,
        )
        if results:
            self._load(results[-1])
        return results

    def fetchone(self) -> Optional[tuple[Any, ...]]:
        self._ensure_open()
        if self._index >= len(self._rows):
            return None
        row = self._rows[self._index]
        self._index += 1
        return row

    def fetchmany(self, size: Optional[int] = None) -> list[tuple[Any, ...]]:
        self._ensure_open()
        n = self.arraysize if size is None else size
        start = self._index
        end = min(len(self._rows), start + n)
        self._index = end
        return self._rows[start:end]

    def fetchall(self) -> list[tuple[Any, ...]]:
        self._ensure_open()
        rows = self._rows[self._index :]
        self._index = len(self._rows)
        return rows

    def setinputsizes(self, sizes: Sequence[Any]) -> None:  # noqa: ARG002
        return None

    def setoutputsize(self, size: Any, column: Any = None) -> None:  # noqa: ARG002
        return None

    def _load(self, result: QueryResult) -> None:
        names = [f["name"] for f in result.fields]
        self._description = (
            [
                (name, None, None, None, None, None, None)
                for name in names
            ]
            if names
            else None
        )
        self._rows = [
            tuple(row.get(name) for name in names) for row in result.rows
        ]
        self._rowcount = (
            result.row_count if result.row_count is not None else len(self._rows)
        )
        self._index = 0

    def _ensure_open(self) -> None:
        if self._closed or self.connection.closed:
            raise InterfaceError("cursor is closed")


class AsyncCursor:
    arraysize = 1

    def __init__(self, connection: "AsyncConnection") -> None:  # noqa: F821
        self.connection = connection
        self._transport: AsyncHttpTransport = connection._transport
        self._rows: list[tuple[Any, ...]] = []
        self._description: Optional[list[tuple]] = None
        self._rowcount = -1
        self._closed = False
        self._index = 0

    @property
    def description(self) -> Optional[list[tuple]]:
        return self._description

    @property
    def rowcount(self) -> int:
        return self._rowcount

    async def close(self) -> None:
        self._closed = True

    async def __aenter__(self) -> "AsyncCursor":
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()

    async def execute(
        self,
        operation: str,
        parameters: Optional[Sequence[Any] | Mapping[str, Any]] = None,
    ) -> "AsyncCursor":
        self._ensure_open()
        query, params = convert_format_params(operation, parameters)
        result = await self._transport.execute(query, params)
        self._load(result)
        return self

    async def executemany(
        self,
        operation: str,
        seq_of_parameters: Iterable[Sequence[Any] | Mapping[str, Any]],
    ) -> "AsyncCursor":
        self._ensure_open()
        batch: list[tuple[str, Sequence[Any]]] = []
        for parameters in seq_of_parameters:
            query, params = convert_format_params(operation, parameters)
            batch.append((query, params))
        if not batch:
            self._rows = []
            self._rowcount = 0
            self._description = None
            return self
        results = await self._transport.execute_batch(batch)
        self._load(results[-1])
        self._rowcount = sum(r.row_count or 0 for r in results)
        return self

    async def execute_batch(
        self,
        statements: Sequence[tuple[str, Sequence[Any] | Mapping[str, Any] | None]],
        *,
        isolation_level: str | None = None,
        read_only: bool | None = None,
        deferrable: bool | None = None,
    ) -> list[QueryResult]:
        self._ensure_open()
        batch: list[tuple[str, Sequence[Any]]] = []
        for operation, parameters in statements:
            query, params = convert_format_params(operation, parameters)
            batch.append((query, params))
        results = await self._transport.execute_batch(
            batch,
            isolation_level=isolation_level,
            read_only=read_only,
            deferrable=deferrable,
        )
        if results:
            self._load(results[-1])
        return results

    async def fetchone(self) -> Optional[tuple[Any, ...]]:
        self._ensure_open()
        if self._index >= len(self._rows):
            return None
        row = self._rows[self._index]
        self._index += 1
        return row

    async def fetchmany(self, size: Optional[int] = None) -> list[tuple[Any, ...]]:
        self._ensure_open()
        n = self.arraysize if size is None else size
        start = self._index
        end = min(len(self._rows), start + n)
        self._index = end
        return self._rows[start:end]

    async def fetchall(self) -> list[tuple[Any, ...]]:
        self._ensure_open()
        rows = self._rows[self._index :]
        self._index = len(self._rows)
        return rows

    def _load(self, result: QueryResult) -> None:
        names = [f["name"] for f in result.fields]
        self._description = (
            [(name, None, None, None, None, None, None) for name in names]
            if names
            else None
        )
        self._rows = [tuple(row.get(name) for name in names) for row in result.rows]
        self._rowcount = (
            result.row_count if result.row_count is not None else len(self._rows)
        )
        self._index = 0

    def _ensure_open(self) -> None:
        if self._closed or self.connection.closed:
            raise InterfaceError("cursor is closed")

