/** Optional WebSocket transport. No process-wide changes to Neon configuration. */
import {
  Client, Pool, type ClientConfig, type PoolConfig, type PoolClient, type WebSocketConstructor,
} from "@neondatabase/serverless";

export type SessionOptions = {
  connectionString: string;
  endpoint: string;
  /** Supply a runtime-specific implementation when upgrade headers are needed. */
  webSocketConstructor?: WebSocketConstructor;
  max?: number;
  idleTimeoutMillis?: number;
  connectionTimeoutMillis?: number;
  maxLifetimeSeconds?: number;
};

/** One pinned PostgreSQL connection per active WebSocket. */
export function createPool(options: SessionOptions): Pool {
  const url = new URL(options.endpoint);
  const secure = url.protocol === "wss:";
  if (!secure && !(url.protocol === "ws:" && ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname))) {
    throw new TypeError("Use wss:// for remote HTTPgres endpoints");
  }
  if (url.username || url.password || url.search || url.hash) {
    throw new TypeError("Use a WebSocket endpoint without credentials, query or fragment");
  }
  const proxy = url.host + (url.pathname === "/" ? "/v2" : url.pathname);
  const socket = options.webSocketConstructor;
  class Session extends Client {
    constructor(config?: string | ClientConfig) {
      super(config);
      const transport = this.neonConfig;
      transport.wsProxy = () => proxy;
      transport.useSecureWebSocket = secure;
      transport.forceDisablePgSSL = true;
      transport.pipelineConnect = false;
      if (socket) transport.webSocketConstructor = socket;
    }
  }

  const config: PoolConfig = {
    connectionString: options.connectionString,
    max: options.max ?? 4,
    connectionTimeoutMillis: options.connectionTimeoutMillis ?? 10000,
    idleTimeoutMillis: options.idleTimeoutMillis ?? 30000,
    maxLifetimeSeconds: options.maxLifetimeSeconds ?? 0,
  };
  const pool = new Pool(config);
  pool.Client = Session;
  // Keep pool.query on this pool's WebSocket even when another library has
  // enabled Neon HTTP queries globally. Pool lifecycle listeners require WS.
  pool.on("connect", () => {});
  return pool;
}

/** No retries. A failed COMMIT has an unknown outcome and discards the session. */
export async function transaction<T>(
  pool: Pool,
  work: (client: PoolClient) => Promise<T>,
): Promise<T> {
  const client = await pool.connect();
  let discard = true;
  try {
    await client.query("BEGIN");
    let result: T;
    try {
      result = await work(client);
    } catch (error) {
      try {
        await client.query("ROLLBACK");
        discard = false;
      } catch {
        // Preserve the original error and discard the broken connection.
      }
      throw error;
    }
    const commit = await client.query("COMMIT");
    if (commit.command !== "COMMIT") throw new Error("Transaction rolled back");
    discard = false;
    return result;
  } finally {
    client.release(discard);
  }
}
