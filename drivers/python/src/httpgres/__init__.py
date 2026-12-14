"""HTTPgres official Python HTTP SQL driver (DB-API 2.0)."""

from .connection import Connection, connect, connect_async, AsyncConnection
from .cursor import Cursor, AsyncCursor
from .errors import (
    DatabaseError,
    DataError,
    Error,
    IntegrityError,
    InterfaceError,
    InternalError,
    NotSupportedError,
    OperationalError,
    ProgrammingError,
    Warning,
)
from .transport import RequestDiagnostics, ServerTimingEntry, parse_server_timing
from . import dbapi

# SQLAlchemy dialect is imported lazily via entry points / httpgres.sqlalchemy

__all__ = [
    "connect",
    "connect_async",
    "Connection",
    "AsyncConnection",
    "Cursor",
    "AsyncCursor",
    "RequestDiagnostics",
    "ServerTimingEntry",
    "parse_server_timing",
    "Warning",
    "Error",
    "InterfaceError",
    "DatabaseError",
    "DataError",
    "OperationalError",
    "IntegrityError",
    "InternalError",
    "ProgrammingError",
    "NotSupportedError",
    "dbapi",
    "apilevel",
    "threadsafety",
    "paramstyle",
]

apilevel = "2.0"
threadsafety = 1
paramstyle = "format"  # also accepts pyformat / numeric ($n) via convert

__version__ = "0.1.0"
