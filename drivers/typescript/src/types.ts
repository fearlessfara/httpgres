export type IsolationLevel =
  | "ReadUncommitted"
  | "ReadCommitted"
  | "RepeatableRead"
  | "Serializable";

export type FetchLike = (
  input: string,
  init?: RequestInit,
) => Promise<Response>;

export type Field = {
  name: string;
  dataTypeID: number;
  tableID?: number;
  columnID?: number;
  dataTypeSize?: number;
  dataTypeModifier?: number;
  format?: string;
};

export type FullQueryResult<Row = Record<string, unknown>> = {
  fields: Field[];
  rows: Row[];
  command: string;
  rowCount: number | null;
  rowAsArray: boolean;
};

export type ServerTimingEntry = {
  name: string;
  /** Duration in milliseconds when `dur=` is present. */
  durMs?: number;
};

/** Optional per-request diagnostics; does not change query return types. */
export type RequestDiagnostics = {
  /** Request serialization through decoded results, in milliseconds. */
  clientDurationMs: number;
  headersMs?: number;
  downloadMs?: number;
  decodeMs?: number;
  /** UTF-8 bytes after content decoding. */
  responseBytes?: number;
  /** Present when the request was a batch or read group. */
  batchSize?: number;
  /** Raw `Server-Timing` header when the gateway emits one. */
  serverTiming?: string;
  serverTimingEntries?: ServerTimingEntry[];
};

export type QueryOptions = {
  arrayMode?: boolean;
  fullResults?: boolean;
  fetchOptions?: RequestInit;
  signal?: AbortSignal;
};

export type TransactionOptions = QueryOptions & {
  isolationLevel?: IsolationLevel;
  readOnly?: boolean;
  deferrable?: boolean;
};

export type HttpgresOptions = TransactionOptions & {
  /** Gateway HTTP(S) origin or full `/sql` URL. Default: derived from connection string host. */
  endpoint?: string;
  /** Override Fetch implementation (Workers, undici, custom). */
  fetch?: FetchLike;
  /**
   * Optional timing / Server-Timing hook. Does not alter query return types.
   *
   * Enable gateway `--server-timing` (off by default) to receive server stages.
   */
  onDiagnostics?: (diagnostics: RequestDiagnostics) => void;
  /**
   * Intentionally unsupported. The `/sql` batch endpoint is an atomic
   * transaction and cannot preserve independent per-query semantics.
   * Use `sql.transaction([...])` / `sql.batch([...])` explicitly instead.
   */
  autoBatch?: never;
};

export type ParameterizedQuery = {
  query: string;
  params: unknown[];
};

/** Parse a W3C `Server-Timing` header value. */
export function parseServerTiming(header: string): ServerTimingEntry[] {
  const out: ServerTimingEntry[] = [];
  for (const part of header.split(",")) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const tokens = trimmed.split(";").map((t) => t.trim());
    const name = tokens[0];
    if (!name) continue;
    let durMs: number | undefined;
    for (let i = 1; i < tokens.length; i++) {
      const token = tokens[i];
      if (token.startsWith("dur=")) {
        const v = Number(token.slice(4));
        if (!Number.isNaN(v)) durMs = v;
      }
    }
    out.push(durMs === undefined ? { name } : { name, durMs });
  }
  return out;
}
