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

export type HttpgresSql = {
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
    data instanceof SqlTemplate ? data.toParameterizedQuery() : { ...data };
  return {
    query: pq.query,
    params: (pq.params ?? []).map(encodeParam),
  };
}

function coerceTypes(raw: FullQueryResult<unknown[]>): FullQueryResult {
  const rows = raw.rows.map((row) => {
    if (!Array.isArray(row)) return row as Record<string, unknown>;
    const obj: Record<string, unknown> = {};
    for (let i = 0; i < raw.fields.length; i++) {
      const field = raw.fields[i];
      const value = row[i];
      obj[field.name] = coerceCell(value, field.dataTypeID);
    }
    return obj;
  });
  return { ...raw, rows, rowAsArray: false };
}

function coerceArray(raw: FullQueryResult<unknown[]>): FullQueryResult<unknown[]> {
  const rows = raw.rows.map((row) => {
    if (!Array.isArray(row)) return row;
    return row.map((value, i) =>
      coerceCell(value, raw.fields[i]?.dataTypeID ?? 0),
    );
  });
  return { ...raw, rows, rowAsArray: true };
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
  ): Promise<unknown> {
    const isBatch = Array.isArray(data);
    const body = isBatch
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

    if (isBatch) {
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

    const t0 =
      typeof performance !== "undefined" && performance.now
        ? performance.now()
        : Date.now();
    let response: Response;
    try {
      response = await fetchImpl(endpoint, {
        method: "POST",
        headers,
        body: JSON.stringify(body),
        ...fetchOptions,
        signal,
      });
    } catch (err) {
      throw new HttpgresError(`Error connecting to database: ${String(err)}`, {
        sourceError: err,
      });
    }

    const serverTiming = response.headers.get("server-timing") ?? undefined;
    const elapsed =
      (typeof performance !== "undefined" && performance.now
        ? performance.now()
        : Date.now()) - t0;

    const finishDiagnostics = (responseBytes?: number) => {
      if (!options.onDiagnostics) return;
      emitDiagnostics({
        clientDurationMs: elapsed,
        responseBytes,
        batchSize: isBatch ? data.length : undefined,
        serverTiming,
        serverTimingEntries: serverTiming
          ? parseServerTiming(serverTiming)
          : undefined,
      });
    };

    if (response.ok) {
      const text = await response.text();
      finishDiagnostics(text.length);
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
        const shaped = am ? coerceArray(result) : coerceTypes(result);
        if (fr) return shaped;
        return shaped.rows;
      };

      if (isBatch) {
        if (!Array.isArray(raw.results)) {
          throw new HttpgresError(
            "HTTPgres internal error: unexpected batch result format",
          );
        }
        return raw.results.map((r, i) => shape(r, i));
      }
      return shape(raw);
    }

    if (response.status === 400) {
      const text = await response.text();
      finishDiagnostics(text.length);
      const json = JSON.parse(text) as Record<string, unknown>;
      throw HttpgresError.fromBody(json);
    }

    const text = await response.text();
    finishDiagnostics(text.length);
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
