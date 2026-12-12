/**
 * Drizzle ORM over HTTPgres HTTP SQL.
 *
 * Reuses Drizzle's `neon-http` session (NeonQueryFunction-compatible) with
 * `@httpgres/client`. Interactive `db.transaction()` is unsupported over HTTP;
 * use `db.batch([...])` for atomic multi-statement batches.
 */
import { httpgres } from "@httpgres/client";
import type { HttpgresOptions, HttpgresSql } from "@httpgres/client";
import { drizzle as drizzleNeonHttp } from "drizzle-orm/neon-http";
import type { DrizzleConfig } from "drizzle-orm";

export type HttpgresDrizzleOptions = HttpgresOptions & {
  /** Passed through to Drizzle (schema, logger, casing, …). */
  drizzle?: DrizzleConfig;
};

/**
 * Create a Drizzle database bound to `@httpgres/client`.
 *
 * @example
 * ```ts
 * const db = createHttpgresDrizzle(process.env.DATABASE_URL!, {
 *   endpoint: "https://db.example.com",
 *   drizzle: { schema },
 * });
 * const rows = await db.select().from(users);
 * ```
 */
export function createHttpgresDrizzle(
  connectionString: string,
  options: HttpgresDrizzleOptions = {},
) {
  const { drizzle: drizzleConfig = {}, ...clientOpts } = options;
  const client = httpgres(connectionString, clientOpts);
  // neon-http accepts any NeonQueryFunction-compatible client.
  return drizzleNeonHttp({ client: client as never, ...drizzleConfig });
}

/**
 * Bind an existing `@httpgres/client` sql handle to Drizzle.
 */
export function drizzleFromClient(
  client: HttpgresSql,
  config: DrizzleConfig = {},
) {
  return drizzleNeonHttp({ client: client as never, ...config });
}

export { httpgres, drizzleNeonHttp };
