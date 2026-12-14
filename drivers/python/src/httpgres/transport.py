"""Neon-compatible HTTP `/sql` transport for sync and async clients."""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Mapping, Optional, Sequence
from urllib.parse import urlparse

import httpx

from .errors import OperationalError, error_from_body


@dataclass
class QueryResult:
    fields: list[dict[str, Any]]
    rows: list[dict[str, Any]]
    command: str
    row_count: Optional[int]
    row_as_array: bool


def resolve_endpoint(connection_string: str, endpoint: Optional[str]) -> str:
    if endpoint:
        return endpoint if endpoint.endswith("/sql") else endpoint.rstrip("/") + "/sql"
    parsed = urlparse(connection_string)
    host = parsed.hostname or "localhost"
    port = f":{parsed.port}" if parsed.port else ""
    return f"https://{host}{port}/sql"


def encode_param(value: Any) -> Any:
    if value is None:
        return None
    if isinstance(value, memoryview):
        return "\\x" + value.tobytes().hex()
    if isinstance(value, (bytes, bytearray)):
        return "\\x" + bytes(value).hex()
    return value


def convert_format_params(
    operation: str, parameters: Optional[Sequence[Any] | Mapping[str, Any]]
) -> tuple[str, list[Any]]:
    """Convert DB-API ``%s`` / ``%(name)s`` placeholders to ``$n``.

    Queries that already use ``$n`` placeholders are passed through unchanged.
    """
    if parameters is None:
        return operation, []

    uses_format = "%s" in operation.replace("%%", "")
    uses_pyformat = "%(" in operation

    if not uses_format and not uses_pyformat:
        if isinstance(parameters, Mapping):
            raise ValueError("mapping parameters require %(name)s placeholders")
        return operation, list(parameters)

    if isinstance(parameters, Mapping):
        params: list[Any] = []
        out: list[str] = []
        i = 0
        while i < len(operation):
            if operation.startswith("%(", i):
                end = operation.find(")s", i)
                if end < 0:
                    raise ValueError("invalid pyformat placeholder")
                name = operation[i + 2 : end]
                params.append(parameters[name])
                out.append(f"${len(params)}")
                i = end + 2
            elif operation.startswith("%%", i):
                out.append("%")
                i += 2
            else:
                out.append(operation[i])
                i += 1
        return "".join(out), params

    params_list = list(parameters)
    out = []
    idx = 0
    i = 0
    while i < len(operation):
        if operation.startswith("%%", i):
            out.append("%")
            i += 2
        elif operation.startswith("%s", i):
            idx += 1
            if idx > len(params_list):
                raise ValueError("not enough parameters for format placeholders")
            out.append(f"${idx}")
            i += 2
        else:
            out.append(operation[i])
            i += 1
    if idx != len(params_list):
        raise ValueError("parameter count mismatch")
    return "".join(out), params_list


def coerce_cell(value: Any, oid: int) -> Any:
    if value is None or not isinstance(value, str):
        return value
    if oid == 16:
        return value in ("t", "true")
    if oid in (20, 21, 23):
        try:
            return int(value)
        except ValueError:
            return value
    if oid in (700, 701, 1700):
        try:
            return float(value)
        except ValueError:
            return value
    if oid in (114, 3802):
        try:
            return json.loads(value)
        except json.JSONDecodeError:
            return value
    return value


def shape_result(raw: dict[str, Any]) -> QueryResult:
    fields = list(raw.get("fields") or [])
    raw_rows = list(raw.get("rows") or [])
    rows: list[dict[str, Any]] = []
    for row in raw_rows:
        if isinstance(row, list):
            obj: dict[str, Any] = {}
            for i, field in enumerate(fields):
                oid = int(field.get("dataTypeID") or 0)
                obj[field["name"]] = coerce_cell(row[i] if i < len(row) else None, oid)
            rows.append(obj)
        elif isinstance(row, dict):
            rows.append(row)
        else:
            rows.append({"value": row})
    row_count = raw.get("rowCount")
    return QueryResult(
        fields=fields,
        rows=rows,
        command=str(raw.get("command") or ""),
        row_count=int(row_count) if row_count is not None else None,
        row_as_array=bool(raw.get("rowAsArray")),
    )


class HttpTransport:
    def __init__(
        self,
        connection_string: str,
        endpoint: Optional[str] = None,
        timeout: float = 30.0,
        client: Optional[httpx.Client] = None,
    ) -> None:
        self.connection_string = connection_string
        self.endpoint = resolve_endpoint(connection_string, endpoint)
        self.timeout = timeout
        self._client = client or httpx.Client(
            timeout=timeout,
            limits=httpx.Limits(
                max_keepalive_connections=8,
                max_connections=16,
                keepalive_expiry=90.0,
            ),
        )
        self._owns_client = client is None

    def close(self) -> None:
        if self._owns_client:
            self._client.close()

    def execute(
        self,
        query: str,
        params: Sequence[Any] | None = None,
        *,
        signal_timeout: float | None = None,
    ) -> QueryResult:
        body = {
            "query": query,
            "params": [encode_param(p) for p in (params or [])],
        }
        raw = self._post(body, batch_headers=None, timeout=signal_timeout)
        return shape_result(raw)

    def execute_batch(
        self,
        queries: Sequence[tuple[str, Sequence[Any]]],
        *,
        isolation_level: str | None = None,
        read_only: bool | None = None,
        deferrable: bool | None = None,
    ) -> list[QueryResult]:
        body = {
            "queries": [
                {"query": q, "params": [encode_param(p) for p in (params or [])]}
                for q, params in queries
            ]
        }
        headers: dict[str, str] = {}
        if isolation_level:
            headers["Neon-Batch-Isolation-Level"] = isolation_level
        if read_only is not None:
            headers["Neon-Batch-Read-Only"] = str(bool(read_only)).lower()
        if deferrable is not None:
            headers["Neon-Batch-Deferrable"] = str(bool(deferrable)).lower()
        raw = self._post(body, batch_headers=headers)
        results = raw.get("results")
        if not isinstance(results, list):
            raise OperationalError("unexpected batch result format")
        return [shape_result(r) for r in results]

    def _post(
        self,
        body: dict[str, Any],
        batch_headers: dict[str, str] | None,
        timeout: float | None = None,
    ) -> dict[str, Any]:
        headers = {
            "content-type": "application/json",
            "Neon-Connection-String": self.connection_string,
            "Neon-Raw-Text-Output": "true",
            "Neon-Array-Mode": "true",
            "Neon-Pool-Opt-In": "true",
        }
        if batch_headers:
            headers.update(batch_headers)
        try:
            response = self._client.post(
                self.endpoint,
                headers=headers,
                json=body,
                timeout=timeout if timeout is not None else self.timeout,
            )
        except httpx.HTTPError as exc:
            raise OperationalError(f"Error connecting to database: {exc}") from exc

        if response.status_code == 200:
            return response.json()
        if response.status_code == 400:
            raise error_from_body(response.json())
        raise OperationalError(
            f"Server error (HTTP status {response.status_code}): {response.text}"
        )


class AsyncHttpTransport:
    def __init__(
        self,
        connection_string: str,
        endpoint: Optional[str] = None,
        timeout: float = 30.0,
        client: Optional[httpx.AsyncClient] = None,
    ) -> None:
        self.connection_string = connection_string
        self.endpoint = resolve_endpoint(connection_string, endpoint)
        self.timeout = timeout
        self._client = client or httpx.AsyncClient(
            timeout=timeout,
            limits=httpx.Limits(
                max_keepalive_connections=8,
                max_connections=16,
                keepalive_expiry=90.0,
            ),
        )
        self._owns_client = client is None

    async def aclose(self) -> None:
        if self._owns_client:
            await self._client.aclose()

    async def execute(
        self,
        query: str,
        params: Sequence[Any] | None = None,
    ) -> QueryResult:
        body = {
            "query": query,
            "params": [encode_param(p) for p in (params or [])],
        }
        raw = await self._post(body, None)
        return shape_result(raw)

    async def execute_batch(
        self,
        queries: Sequence[tuple[str, Sequence[Any]]],
        *,
        isolation_level: str | None = None,
        read_only: bool | None = None,
        deferrable: bool | None = None,
    ) -> list[QueryResult]:
        body = {
            "queries": [
                {"query": q, "params": [encode_param(p) for p in (params or [])]}
                for q, params in queries
            ]
        }
        headers: dict[str, str] = {}
        if isolation_level:
            headers["Neon-Batch-Isolation-Level"] = isolation_level
        if read_only is not None:
            headers["Neon-Batch-Read-Only"] = str(bool(read_only)).lower()
        if deferrable is not None:
            headers["Neon-Batch-Deferrable"] = str(bool(deferrable)).lower()
        raw = await self._post(body, headers)
        results = raw.get("results")
        if not isinstance(results, list):
            raise OperationalError("unexpected batch result format")
        return [shape_result(r) for r in results]

    async def _post(
        self,
        body: dict[str, Any],
        batch_headers: dict[str, str] | None,
    ) -> dict[str, Any]:
        headers = {
            "content-type": "application/json",
            "Neon-Connection-String": self.connection_string,
            "Neon-Raw-Text-Output": "true",
            "Neon-Array-Mode": "true",
            "Neon-Pool-Opt-In": "true",
        }
        if batch_headers:
            headers.update(batch_headers)
        try:
            response = await self._client.post(
                self.endpoint, headers=headers, json=body
            )
        except httpx.HTTPError as exc:
            raise OperationalError(f"Error connecting to database: {exc}") from exc

        if response.status_code == 200:
            return response.json()
        if response.status_code == 400:
            raise error_from_body(response.json())
        raise OperationalError(
            f"Server error (HTTP status {response.status_code}): {response.text}"
        )
