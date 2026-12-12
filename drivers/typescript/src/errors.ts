/** PostgreSQL error fields mirrored from Neon HTTP / HTTPgres `/sql`. */
export type HttpgresErrorFields = {
  severity?: string;
  code?: string;
  detail?: string;
  hint?: string;
  position?: string;
  internalPosition?: string;
  internalQuery?: string;
  where?: string;
  schema?: string;
  table?: string;
  column?: string;
  dataType?: string;
  constraint?: string;
  file?: string;
  line?: string;
  routine?: string;
  sourceError?: unknown;
};

const ERROR_FIELDS = [
  "severity",
  "code",
  "detail",
  "hint",
  "position",
  "internalPosition",
  "internalQuery",
  "where",
  "schema",
  "table",
  "column",
  "dataType",
  "constraint",
  "file",
  "line",
  "routine",
] as const;

export class HttpgresError extends Error {
  name = "HttpgresError";
  severity?: string;
  code?: string;
  detail?: string;
  hint?: string;
  position?: string;
  internalPosition?: string;
  internalQuery?: string;
  where?: string;
  schema?: string;
  table?: string;
  column?: string;
  dataType?: string;
  constraint?: string;
  file?: string;
  line?: string;
  routine?: string;
  sourceError?: unknown;

  constructor(message: string, fields: HttpgresErrorFields = {}) {
    super(message);
    Object.setPrototypeOf(this, new.target.prototype);
    this.severity = fields.severity;
    this.code = fields.code;
    this.detail = fields.detail;
    this.hint = fields.hint;
    this.position = fields.position;
    this.internalPosition = fields.internalPosition;
    this.internalQuery = fields.internalQuery;
    this.where = fields.where;
    this.schema = fields.schema;
    this.table = fields.table;
    this.column = fields.column;
    this.dataType = fields.dataType;
    this.constraint = fields.constraint;
    this.file = fields.file;
    this.line = fields.line;
    this.routine = fields.routine;
    this.sourceError = fields.sourceError;
  }

  static fromBody(body: Record<string, unknown>): HttpgresError {
    const fields: HttpgresErrorFields = {};
    for (const key of ERROR_FIELDS) {
      const value = body[key];
      if (value != null) {
        fields[key] = String(value);
      }
    }
    return new HttpgresError(String(body.message ?? "query failed"), fields);
  }
}

export { ERROR_FIELDS };
