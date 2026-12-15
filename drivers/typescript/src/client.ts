import { HttpgresError } from "./errors.js";
import { SqlTemplate, UnsafeRawSql } from "./sql.js";
import {
  parseServerTiming,
  type FetchLike,
  type FullQueryResult,
  type HttpgresOptions,
  type ParameterizedQuery,
  type QueryOptions,
  type RequestDiagnostics,
  type TransactionOptions,
} from "./types.js";

export type ReadGroupOptions = {
  maxQueries?: number;
  maxBytes?: number;
  signal?: AbortSignal;
};

function utf8Size(text: string): number {
  return typeof Buffer !== "undefined"
    ? Buffer.byteLength(text, "utf8") : new TextEncoder().encode(text).byteLength;
}

export type HttpgresSql = {
  /** New request-local queue for explicitly independent, stateless reads. */
  readGroup(options?: ReadGroupOptions): (query: string, params?: unknown[]) => Promise<unknown>;
  (strings: TemplateStringsArray, ...values: unknown[]): QueryPromise;
  query(
    query: string,
    params?: unknown[],
    options?: QueryOptions,
  ): QueryPromise;
  /**
   * Atomic batch transaction in one HTTP round trip.
   * Alias of {@link HttpgresSql.transaction}.
   */
  batch(
    queries:
      | Array<QueryPromise | ParameterizedQuery | SqlTemplate>
      | ((
          sql: HttpgresSql,
        ) => Array<QueryPromise | ParameterizedQuery | SqlTemplate>),
    options?: TransactionOptions,
  ): Promise<unknown[]>;
  transaction(
    queries:
      | Array<QueryPromise | ParameterizedQuery | SqlTemplate>
      | ((
          sql: HttpgresSql,
        ) => Array<QueryPromise | ParameterizedQuery | SqlTemplate>),
    options?: TransactionOptions,
  ): Promise<unknown[]>;
  unsafe(rawSql: string): UnsafeRawSql;
};

type PendingQuery = {
  data: ParameterizedQuery | SqlTemplate;
  options?: QueryOptions;
};

export class QueryPromise implements PromiseLike<unknown> {
  readonly data: ParameterizedQuery | SqlTemplate;
  readonly options?: QueryOptions;
  private readonly run: (
    data:
      | ParameterizedQuery
      | SqlTemplate
      | Array<ParameterizedQuery | SqlTemplate>,
    opts?: QueryOptions | QueryOptions[],
    txn?: TransactionOptions,
  ) => Promise<unknown>;

  constructor(
    run: QueryPromise["run"],
    data: ParameterizedQuery | SqlTemplate,
    options?: QueryOptions,
  ) {
    this.run = run;
    this.data = data;
    this.options = options;
  }

  then<TResult1 = unknown, TResult2 = never>(
    onfulfilled?:
      | ((value: unknown) => TResult1 | PromiseLike<TResult1>)
      | null,
    onrejected?:
      | ((reason: unknown) => TResult2 | PromiseLike<TResult2>)
      | null,
  ): Promise<TResult1 | TResult2> {
    return this.run(this.data, this.options).then(onfulfilled, onrejected);
  }

  /** Convert to a native Promise (useful for `assert.rejects` / `await Promise`). */
  toPromise(): Promise<unknown> {
    return this.run(this.data, this.options);
  }
}

function resolveEndpoint(connectionString: string, endpoint?: string): string {
  if (endpoint) {
    if (endpoint.endsWith("/sql")) return endpoint;
    return endpoint.replace(/\/$/, "") + "/sql";
  }
  const url = new URL(connectionString);
  const proto = url.protocol === "postgres:" || url.protocol === "postgresql:"
    ? "https:"
    : url.protocol;
  const port = url.port ? `:${url.port}` : "";
  return `${proto}//${url.hostname}${port}/sql`;
}

function encodeParam(value: unknown): unknown {
  if (value === undefined) return null;
  if (typeof Buffer !== "undefined" && Buffer.isBuffer(value)) {
    return "\\x" + value.toString("hex");
  }
  if (value instanceof Uint8Array) {
    return (
      "\\x" +
      Array.from(value)
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("")
    );
  }
  if (value instanceof Date) return value.toISOString();
  if (typeof value === "bigint") return value.toString();
  return value;
}

function prepareQuery(data: ParameterizedQuery | SqlTemplate): ParameterizedQuery {
  const pq =
    data instanceof SqlTemplate ? data.toParameterizedQuery() : data;
  return {
    query: pq.query,
    params: (pq.params ?? []).map(encodeParam),
  };
}

// JSON.parse owns these arrays exclusively. Reuse their storage and avoid
// allocating a second rows array, a second envelope and one array per row.
function shapeResult(raw: FullQueryResult<unknown[]>, arrayMode: boolean, full: boolean) {
  const { fields, rows } = raw;
  const output: unknown[] = rows;
  for (let r = 0; r < rows.length; r++) {
    const row = rows[r];
    if (!Array.isArray(row)) continue;
    if (arrayMode) {
      for (let i = 0; i < row.length; i++) {
        row[i] = coerceCell(row[i], fields[i]?.dataTypeID ?? 0);
      }
    } else {
      const obj: Record<string, unknown> = {};
      for (let i = 0; i < fields.length; i++) {
        const { name, dataTypeID } = fields[i];
        const value = coerceCell(row[i], dataTypeID);
        if (name === "__proto__") {
          Object.defineProperty(obj, name, { value, enumerable: true, configurable: true, writable: true });
        } else {
          obj[name] = value;
        }
      }
      output[r] = obj;
    }
  }
  if (!full) return output;
  raw.rowAsArray = arrayMode;
  return raw;
}

function now(): number {
  return typeof performance === "undefined" ? Date.now() : performance.now();
}

/** Minimal OID coercions for common types when gateway returns text cells. */
function coerceCell(value: unknown, oid: number): unknown {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string") return value;
  switch (oid) {
    case 16: // bool
      return value === "t" || value === "true";
    case 20: // int8
    case 21: // int2
    case 23: // int4
      return Number(value);
    case 700: // float4
    case 701: // float8
    case 1700: // numeric
      return Number(value);
    case 114: // json
    case 3802: // jsonb
      try {
        return JSON.parse(value);
      } catch {
        return value;
      }
    default:
      return value;
  }
}

/**
 * Create an HTTPgres HTTP SQL client (Neon-compatible `/sql` transport).
 *
 * Works in Node.js, Bun, Deno, Cloudflare Workers, and other Fetch environments.
 * Reuse the returned client across warm serverless invocations so the runtime
 * can keep HTTP connections alive — do not construct a new client per query.
 *
 * WebSocket / interactive session features are **not** included in this package.
 *
 * `autoBatch` is intentionally unsupported: the batch endpoint is transactional.
 * Use `sql.transaction([...])` / `sql.batch([...])` for explicit multi-query RTTs.
 */
export function httpgres(
  connectionString: string,
  options: HttpgresOptions = {},
): HttpgresSql {
  if (!connectionString || typeof connectionString !== "string") {
    throw new TypeError("connectionString is required");
  }

  const endpoint = resolveEndpoint(connectionString, options.endpoint);
  const fetchImpl: FetchLike = options.fetch ?? globalThis.fetch.bind(globalThis);
  // Reused across warm requests — avoid rebuilding static header objects.
  const baseHeaders: Readonly<Record<string, string>> = {
    "content-type": "application/json",
    "Neon-Connection-String": connectionString,
    "Neon-Raw-Text-Output": "true",
    "Neon-Array-Mode": "true",
    "Neon-Pool-Opt-In": "true",
  };

  function emitDiagnostics(partial: RequestDiagnostics): void {
    options.onDiagnostics?.(partial);
  }

  async function execute(
    data: ParameterizedQuery | SqlTemplate | Array<ParameterizedQuery | SqlTemplate>,
    allOpts?: QueryOptions | QueryOptions[],
    txnOpts?: TransactionOptions,
    readBody?: string,
  ): Promise<unknown> {
    const isBatch = Array.isArray(data);
    const body = readBody ? undefined : isBatch
      ? { queries: data.map((q) => prepareQuery(q)) }
      : prepareQuery(data);

    const arrayMode =
      txnOpts?.arrayMode ??
      (!Array.isArray(allOpts) ? allOpts?.arrayMode : undefined) ??
      options.arrayMode ??
      false;
    const fullResults =
      txnOpts?.fullResults ??
      (!Array.isArray(allOpts) ? allOpts?.fullResults : undefined) ??
      options.fullResults ??
      false;

    const headers: Record<string, string> = { ...baseHeaders };

    if (isBatch && !readBody) {
      const isolation =
        txnOpts?.isolationLevel ?? options.isolationLevel;
      const readOnly = txnOpts?.readOnly ?? options.readOnly;
      const deferrable = txnOpts?.deferrable ?? options.deferrable;
      if (isolation) headers["Neon-Batch-Isolation-Level"] = isolation;
      if (readOnly !== undefined)
        headers["Neon-Batch-Read-Only"] = String(readOnly);
      if (deferrable !== undefined)
        headers["Neon-Batch-Deferrable"] = String(deferrable);
    }

    const fetchOptions: RequestInit = {
      ...(options.fetchOptions ?? {}),
      ...(!Array.isArray(allOpts) ? allOpts?.fetchOptions : undefined),
      ...(txnOpts?.fetchOptions ?? {}),
    };

    const signal =
      txnOpts?.signal ??
      (!Array.isArray(allOpts) ? allOpts?.signal : undefined) ??
      options.signal ??
      fetchOptions.signal;

    const diagnostics = options.onDiagnostics;
    const t0 = diagnostics ? now() : 0;
    let response: Response;
    try {
      response = await fetchImpl(readBody ? endpoint + "/reads" : endpoint, {
        method: "POST",
        headers,
        body: readBody ?? JSON.stringify(body),
        ...fetchOptions,
        signal,
      });
    } catch (err) {
      throw new HttpgresError(`Error connecting to database: ${String(err)}`, {
        sourceError: err,
      });
    }

    const received = diagnostics ? now() : 0;
    const text = await response.text();
    const downloaded = diagnostics ? now() : 0;
    const finishDiagnostics = () => {
      if (!diagnostics) return;
      const end = now();
      const serverTiming = response.headers.get("server-timing") ?? undefined;
      emitDiagnostics({
        clientDurationMs: end - t0,
        headersMs: received - t0,
        downloadMs: downloaded - received,
        decodeMs: end - downloaded,
        responseBytes: utf8Size(text),
        batchSize: isBatch ? data.length : undefined,
        serverTiming,
        serverTimingEntries: serverTiming ? parseServerTiming(serverTiming) : undefined,
      });
    };

    if (response.ok) {
      const raw = JSON.parse(text) as {
        results?: FullQueryResult<unknown[]>[];
      } & FullQueryResult<unknown[]>;

      const shape = (result: FullQueryResult<unknown[]>, idx?: number) => {
        const local =
          Array.isArray(allOpts) && idx !== undefined
            ? allOpts[idx]
            : undefined;
        const am = local?.arrayMode ?? arrayMode;
        const fr = local?.fullResults ?? fullResults;
        return shapeResult(result, am, fr);
      };

      if (isBatch) {
        if (!Array.isArray(raw.results) || raw.results.length !== data.length) {
          throw new HttpgresError(
            "HTTPgres internal error: unexpected batch result format",
          );
        }
        const results = raw.results.map((r, i) => {
          if (readBody && r && "error" in r) {
            return HttpgresError.fromBody(r.error as Record<string, unknown>);
          }
          return shape(r, i);
        });
        finishDiagnostics();
        return results;
      }
      const result = shape(raw);
      finishDiagnostics();
      return result;
    }

    if (response.status === 400) {
      finishDiagnostics();
      const json = JSON.parse(text) as Record<string, unknown>;
      throw HttpgresError.fromBody(json);
    }

    finishDiagnostics();
    throw new HttpgresError(
      `Server error (HTTP status ${response.status}): ${text}`,
    );
  }

  function templateFn(
    strings: TemplateStringsArray,
    ...values: unknown[]
  ): QueryPromise {
    if (!Array.isArray(strings) || !Array.isArray(strings.raw)) {
      throw new Error(
        "Call as a tagged template: sql`SELECT ${value}`. Use sql.query() for $1 placeholders.",
      );
    }
    return new QueryPromise(execute, new SqlTemplate(strings, values));
  }

  templateFn.query = (
    query: string,
    params: unknown[] = [],
    queryOpts?: QueryOptions,
  ) => new QueryPromise(execute, { query, params }, queryOpts);

  // The caller creates a group per logical request. No process-global queue,
  // SQL classification, delayed timer, or fallback to a transactional endpoint.
  templateFn.readGroup = (config: ReadGroupOptions = {}) => {
    const { maxQueries = 20, maxBytes = 262144, signal } = config;
    if (![maxQueries, maxBytes].every(n => Number.isSafeInteger(n) && n > 0)) {
      throw new RangeError("Read group limits must be positive integers");
    }
    type Entry = {
      data: ParameterizedQuery;
      json: string;
      resolve: (value: unknown) => void;
      reject: (reason: unknown) => void;
    };
    const envelopeBytes = '{"queries":[]}'.length;
    let queue: Entry[] = [];
    let bytes = envelopeBytes;

    async function flush() {
      if (!queue.length) return;
      const entries = queue;
      queue = [];
      bytes = envelopeBytes;
      try {
        signal?.throwIfAborted();
        const results = await execute(
          entries.map(e => e.data), undefined, { signal },
          '{"queries":[' + entries.map(e => e.json).join(",") + "]}",
        ) as unknown[];
        entries.forEach(({ resolve, reject }, i) => {
          const result = results[i];
          if (result instanceof HttpgresError) reject(result);
          else resolve(result);
        });
      } catch (error) {
        for (const entry of entries) entry.reject(error);
      }
    }

    return (query: string, params: unknown[] = []) => new Promise<unknown>((resolve, reject) => {
      signal?.throwIfAborted();
      const data = prepareQuery({ query, params });
      const json = JSON.stringify(data);
      const size = utf8Size(json);
      if (size + envelopeBytes > maxBytes) throw new RangeError("Read exceeds maxBytes");
      if (queue.length >= maxQueries || bytes + 1 + size > maxBytes) void flush();
      if (!queue.length) queueMicrotask(flush);
      bytes += size + (queue.length ? 1 : 0);
      queue.push({ data, json, resolve, reject });
    });
  };

  templateFn.unsafe = (rawSql: string) => new UnsafeRawSql(rawSql);

  templateFn.transaction = async (
    queries:
      | Array<QueryPromise | ParameterizedQuery | SqlTemplate>
      | ((
          sql: HttpgresSql,
        ) => Array<QueryPromise | ParameterizedQuery | SqlTemplate>),
    txnOpts?: TransactionOptions,
  ) => {
    const list =
      typeof queries === "function"
        ? queries(templateFn as HttpgresSql)
        : queries;
    if (!Array.isArray(list)) {
      throw new Error("transaction() expects an array of queries");
    }

    const pending: PendingQuery[] = list.map((item) => {
      if (item instanceof QueryPromise) {
        return { data: item.data, options: item.options };
      }
      if (item instanceof SqlTemplate) {
        return { data: item };
      }
      if (
        item &&
        typeof item === "object" &&
        "query" in item &&
        typeof (item as ParameterizedQuery).query === "string"
      ) {
        return { data: item as ParameterizedQuery };
      }
      throw new Error(
        "transaction() expects QueryPromise values from sql`...` / sql.query()",
      );
    });

    return execute(
      pending.map((p) => p.data),
      pending.map((p) => p.options ?? {}),
      txnOpts,
    ) as Promise<unknown[]>;
  };

  // Explicit batch helper — same atomic transaction semantics as transaction().
  templateFn.batch = templateFn.transaction;

  return templateFn as HttpgresSql;
}
