use clap::{Parser, Subcommand};

#[derive(Debug, Clone, Parser)]
#[command(
    name = "httpgres",
    about = "PostgreSQL over HTTPS / WebSockets gateway",
    version,
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[command(flatten)]
    pub serve: ServeArgs,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Run the HTTPgres gateway (default when no subcommand is given).
    Serve(ServeArgs),
    /// Local TCP → WebSocket bridge for unmodified PostgreSQL clients.
    Bridge(BridgeArgs),
}

#[derive(Debug, Clone, Parser)]
pub struct ServeArgs {
    /// Address to listen on (HTTP/WS; terminate TLS at a reverse proxy in production).
    #[arg(long, env = "HTTPGRES_LISTEN_ADDR", default_value = "0.0.0.0:8080")]
    pub listen_addr: String,

    /// Upstream PostgreSQL host (allowlisted; client hosts in connection strings / WS address params are ignored).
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

    /// Query / idle-in-transaction timeout in milliseconds (HTTP SQL pools).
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

    /// Maximum concurrent WebSocket sessions.
    #[arg(long, env = "HTTPGRES_MAX_WS_SESSIONS", default_value_t = 128)]
    pub max_ws_sessions: usize,

    /// Idle WebSocket session timeout in milliseconds.
    #[arg(long, env = "HTTPGRES_WS_IDLE_TIMEOUT_MS", default_value_t = 300_000)]
    pub ws_idle_timeout_ms: u64,

    /// Maximum WebSocket binary frame / message size in bytes.
    #[arg(long, env = "HTTPGRES_WS_MAX_MESSAGE_BYTES", default_value_t = 16 * 1024 * 1024)]
    pub ws_max_message_bytes: usize,

    /// Log format: `text` or `json`.
    #[arg(long, env = "HTTPGRES_LOG_FORMAT", default_value = "text")]
    pub log_format: String,
}

/// Back-compat alias used by library / tests.
pub type Args = ServeArgs;

#[derive(Debug, Clone, Parser)]
pub struct BridgeArgs {
    /// Local TCP listen address (defaults to localhost).
    #[arg(long, env = "HTTPGRES_BRIDGE_LISTEN", default_value = "127.0.0.1:5432")]
    pub listen: String,

    /// Gateway WebSocket endpoint (ws:// or wss://), e.g. `ws://127.0.0.1:8080/v2`.
    #[arg(long, env = "HTTPGRES_BRIDGE_ENDPOINT")]
    pub endpoint: String,

    #[arg(long, env = "HTTPGRES_BRIDGE_MAX_SESSIONS", default_value_t = 64)]
    pub max_sessions: usize,

    #[arg(
        long,
        env = "HTTPGRES_BRIDGE_IDLE_TIMEOUT_MS",
        default_value_t = 300_000
    )]
    pub idle_timeout_ms: u64,

    #[arg(
        long,
        env = "HTTPGRES_BRIDGE_CONNECT_TIMEOUT_MS",
        default_value_t = 10_000
    )]
    pub connect_timeout_ms: u64,

    /// Log format: `text` or `json`.
    #[arg(long, env = "HTTPGRES_LOG_FORMAT", default_value = "text")]
    pub log_format: String,
}
