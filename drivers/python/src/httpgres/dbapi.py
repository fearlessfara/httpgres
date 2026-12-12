"""DB-API 2.0 module constants and type objects."""

from . import connection as _connection
from . import errors

apilevel = "2.0"
threadsafety = 1
paramstyle = "format"

connect = _connection.connect

Warning = errors.Warning
Error = errors.Error
InterfaceError = errors.InterfaceError
DatabaseError = errors.DatabaseError
DataError = errors.DataError
OperationalError = errors.OperationalError
IntegrityError = errors.IntegrityError
InternalError = errors.InternalError
ProgrammingError = errors.ProgrammingError
NotSupportedError = errors.NotSupportedError


class DATE:
    pass


class TIME:
    pass


class TIMESTAMP:
    pass


class BINARY:
    pass


class STRING:
    pass


class NUMBER:
    pass


class ROWID:
    pass


def Date(year, month, day):  # noqa: N802
    import datetime

    return datetime.date(year, month, day)


def Time(hour, minute, second):  # noqa: N802
    import datetime

    return datetime.time(hour, minute, second)


def Timestamp(year, month, day, hour, minute, second):  # noqa: N802
    import datetime

    return datetime.datetime(year, month, day, hour, minute, second)


def Binary(data):  # noqa: N802
    return bytes(data)
