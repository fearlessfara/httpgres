use clap::Parser;

#[derive(Debug, Clone, Parser)]
#[command(name = "httpgres", about = "PostgreSQL over HTTPS gateway", version)]
pub struct Args {
    /// Address to listen on (HTTP; terminate TLS at a reverse proxy in production).
    #[arg(long, env = "HTTPGRES_LISTEN_ADDR", default_value = "0.0.0.0:8080")]
    pub listen_addr: String,

    /// Upstream PostgreSQL host (allowlisted; client hosts in connection strings are ignored).
    #[arg(long, env = "HTTPGRES_UPSTREAM_HOST", default_value = "127.0.0.1")]
    pub upstream_host: String,

    #[arg(long, env = "HTTPGRES_UPSTREAM_PORT", default_value_t = 5432)]
    pub upstream_port: u16,

    #[arg(long, env = "HTTPGRES_MAX_CONNECTIONS", default_value_t = 100)]
    pub max_connections: usize,

    #[arg(long, env = "HTTPGRES_MAX_CONNECTIONS_PER_POOL", default_value_t = 8)]
    pub max_connections_per_pool: usize,

    #[arg(long, env = "HTTPGRES_MAX_POOLS", default_value_t = 64)]
    pub max_pools: usize,

    /// Query / idle-in-transaction timeout in milliseconds.
    #[arg(long, env = "HTTPGRES_STATEMENT_TIMEOUT_MS", default_value_t = 30_000)]
    pub statement_timeout_ms: u64,

    #[arg(long, env = "HTTPGRES_ACQUIRE_TIMEOUT_MS", default_value_t = 5_000)]
    pub acquire_timeout_ms: u64,

    #[arg(long, env = "HTTPGRES_CONNECT_TIMEOUT_MS", default_value_t = 5_000)]
    pub connect_timeout_ms: u64,

    #[arg(long, env = "HTTPGRES_MAX_REQUEST_BYTES", default_value_t = 10 * 1024 * 1024)]
    pub max_request_bytes: usize,

    #[arg(long, env = "HTTPGRES_MAX_RESPONSE_BYTES", default_value_t = 10 * 1024 * 1024)]
    pub max_response_bytes: usize,

    /// Log format: `text` or `json`.
    #[arg(long, env = "HTTPGRES_LOG_FORMAT", default_value = "text")]
    pub log_format: String,
}
