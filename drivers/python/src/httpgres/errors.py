"""DB-API 2.0 exception hierarchy with PostgreSQL SQLSTATE fields."""


class Warning(Exception):
    """DB-API Warning."""


class Error(Exception):
    """Base DB-API Error."""

    def __init__(self, message: str = "", **fields: object) -> None:
        super().__init__(message)
        self.message = message
        self.severity = fields.get("severity")
        self.code = fields.get("code")
        self.detail = fields.get("detail")
        self.hint = fields.get("hint")
        self.position = fields.get("position")
        self.schema = fields.get("schema")
        self.table = fields.get("table")
        self.column = fields.get("column")
        self.constraint = fields.get("constraint")
        self.pgcode = self.code


class InterfaceError(Error):
    """Interface / client misuse."""


class DatabaseError(Error):
    """Database-related error."""


class DataError(DatabaseError):
    """Data processing error."""


class OperationalError(DatabaseError):
    """Operational / connection error."""


class IntegrityError(DatabaseError):
    """Integrity constraint violation."""


class InternalError(DatabaseError):
    """Internal database error."""


class ProgrammingError(DatabaseError):
    """Programming / SQL error."""


class NotSupportedError(DatabaseError):
    """Unsupported DB-API feature (e.g. interactive transactions over HTTP)."""


def error_from_body(body: dict) -> DatabaseError:
    message = str(body.get("message") or "query failed")
    code = body.get("code")
    fields = {
        "severity": body.get("severity"),
        "code": code,
        "detail": body.get("detail"),
        "hint": body.get("hint"),
        "position": body.get("position"),
        "schema": body.get("schema"),
        "table": body.get("table"),
        "column": body.get("column"),
        "constraint": body.get("constraint"),
    }
    if isinstance(code, str):
        if code.startswith("23"):
            return IntegrityError(message, **fields)
        if code.startswith("42") or code.startswith("426"):
            return ProgrammingError(message, **fields)
        if code.startswith("08") or code in {"28000", "28P01"}:
            return OperationalError(message, **fields)
    return DatabaseError(message, **fields)
