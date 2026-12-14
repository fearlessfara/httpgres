use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand};

/// How TLS is satisfied for this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    /// In-process rustls with PEM cert/key.
    InProcess,
    /// Plain HTTP; TLS terminated by a trusted reverse proxy / tunnel.
    ExternallyTerminated,
    /// Plain HTTP allowed only for trusted local / loopback deployments.
    TrustedLocal,
}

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
#[allow(clippy::large_enum_variant)]
pub enum Command {
    /// Run the HTTPgres gateway (default when no subcommand is given).
    Serve(ServeArgs),
    /// Local TCP → WebSocket bridge for unmodified PostgreSQL clients.
    Bridge(BridgeArgs),
}

#[derive(Debug, Clone, Parser)]
pub struct ServeArgs {
    /// Address to listen on.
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

    /// Max pending acquire waiters per identity pool (`0` = unlimited).
    #[arg(
        long,
        env = "HTTPGRES_MAX_PENDING_ACQUIRES_PER_POOL",
        default_value_t = 0
    )]
    pub max_pending_acquires_per_pool: usize,

    /// Max pending acquire waiters process-wide (`0` = unlimited).
    #[arg(
        long,
        env = "HTTPGRES_MAX_PENDING_ACQUIRES_GLOBAL",
        default_value_t = 0
    )]
    pub max_pending_acquires_global: usize,

    /// Query / idle-in-transaction timeout in milliseconds (HTTP SQL pools).
    #[arg(long, env = "HTTPGRES_STATEMENT_TIMEOUT_MS", default_value_t = 30_000)]
    pub statement_timeout_ms: u64,

    #[arg(long, env = "HTTPGRES_ACQUIRE_TIMEOUT_MS", default_value_t = 5_000)]
    pub acquire_timeout_ms: u64,

    #[arg(long, env = "HTTPGRES_CONNECT_TIMEOUT_MS", default_value_t = 5_000)]
    pub connect_timeout_ms: u64,

    /// Idle pooled connection timeout (seconds).
    #[arg(long, env = "HTTPGRES_IDLE_TIMEOUT_SECS", default_value_t = 30)]
    pub idle_timeout_secs: u64,

    /// Max pooled connection lifetime (seconds).
    #[arg(long, env = "HTTPGRES_MAX_LIFETIME_SECS", default_value_t = 15 * 60)]
    pub max_lifetime_secs: u64,

    /// Background idle-pool cleanup interval (seconds).
    #[arg(
        long,
        env = "HTTPGRES_IDLE_CLEANUP_INTERVAL_SECS",
        default_value_t = 15
    )]
    pub idle_cleanup_interval_secs: u64,

    /// Re-check identity credentials at most this often (seconds). Detects
    /// password revocation without auth-storming every acquire.
    #[arg(long, env = "HTTPGRES_REVALIDATE_INTERVAL_SECS", default_value_t = 300)]
    pub revalidate_interval_secs: u64,

    /// Max queries in one HTTP batch.
    #[arg(long, env = "HTTPGRES_MAX_BATCH_QUERIES", default_value_t = 100)]
    pub max_batch_queries: usize,

    /// Upstream PostgreSQL TLS mode: `disable`, `require`, `verify-ca`, `verify-full`.
    #[arg(long, env = "HTTPGRES_UPSTREAM_SSLMODE", default_value = "disable")]
    pub upstream_sslmode: String,

    /// PEM bundle of trusted CAs for upstream TLS (`verify-ca` / `verify-full`).
    #[arg(long, env = "HTTPGRES_UPSTREAM_SSLROOTCERT")]
    pub upstream_sslrootcert: Option<PathBuf>,

    /// Request body limit (default 1 MiB).
    #[arg(long, env = "HTTPGRES_MAX_REQUEST_BYTES", default_value_t = 1024 * 1024)]
    pub max_request_bytes: usize,

    /// Response size limit (default 4 MiB).
    #[arg(long, env = "HTTPGRES_MAX_RESPONSE_BYTES", default_value_t = 4 * 1024 * 1024)]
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

    /// PEM certificate chain for optional in-process TLS.
    #[arg(long, env = "HTTPGRES_TLS_CERT")]
    pub tls_cert: Option<PathBuf>,

    /// PEM private key for optional in-process TLS.
    #[arg(long, env = "HTTPGRES_TLS_KEY")]
    pub tls_key: Option<PathBuf>,

    /// Explicitly allow plain HTTP on non-loopback (local/dev only).
    #[arg(long, env = "HTTPGRES_TRUSTED_LOCAL", default_value_t = false)]
    pub trusted_local: bool,

    /// Plain HTTP is intentional because TLS is terminated by a reverse proxy / Cloudflare Tunnel.
    #[arg(
        long,
        env = "HTTPGRES_TLS_TERMINATED_EXTERNALLY",
        default_value_t = false
    )]
    pub tls_terminated_externally: bool,

    /// Trust `X-Forwarded-For` / `X-Real-IP` for auth rate-limit keys (only behind a trusted proxy).
    #[arg(
        long,
        env = "HTTPGRES_TRUST_FORWARDED_HEADERS",
        default_value_t = false
    )]
    pub trust_forwarded_headers: bool,

    /// Max failed auth attempts per key within the window before lockout.
    #[arg(long, env = "HTTPGRES_AUTH_MAX_FAILURES", default_value_t = 10)]
    pub auth_max_failures: u32,

    /// Auth failure sliding window (seconds).
    #[arg(long, env = "HTTPGRES_AUTH_FAILURE_WINDOW_SECS", default_value_t = 60)]
    pub auth_failure_window_secs: u64,

    /// Lockout duration after exceeding auth failure threshold (seconds).
    #[arg(long, env = "HTTPGRES_AUTH_LOCKOUT_SECS", default_value_t = 60)]
    pub auth_lockout_secs: u64,

    /// Bound on tracked auth-abuse keys (DoS protection for the limiter itself).
    #[arg(long, env = "HTTPGRES_AUTH_TRACKER_MAX_KEYS", default_value_t = 10_000)]
    pub auth_tracker_max_keys: usize,

    /// Optional OTLP HTTP endpoint for OpenTelemetry traces (e.g. http://127.0.0.1:4318).
    #[arg(long, env = "HTTPGRES_OTEL_ENDPOINT")]
    pub otel_endpoint: Option<String>,

    /// Global request rate limit (requests per window). `0` disables.
    #[arg(long, env = "HTTPGRES_RATE_LIMIT_GLOBAL_RPS", default_value_t = 0)]
    pub rate_limit_global_rps: u32,

    /// Per-client-IP request rate limit. `0` disables.
    #[arg(long, env = "HTTPGRES_RATE_LIMIT_PER_IP_RPS", default_value_t = 0)]
    pub rate_limit_per_ip_rps: u32,

    /// Per-Postgres-username request rate limit. `0` disables.
    #[arg(
        long,
        env = "HTTPGRES_RATE_LIMIT_PER_IDENTITY_RPS",
        default_value_t = 0
    )]
    pub rate_limit_per_identity_rps: u32,

    /// Rate-limit window in milliseconds.
    #[arg(long, env = "HTTPGRES_RATE_LIMIT_WINDOW_MS", default_value_t = 1_000)]
    pub rate_limit_window_ms: u64,

    /// Max concurrent Postgres authentication / first-connect attempts.
    #[arg(long, env = "HTTPGRES_AUTH_MAX_CONCURRENT", default_value_t = 32)]
    pub auth_max_concurrent: usize,

    /// Optional gateway API keys: `key:scope,scope;key2:admin` (scopes: sql, metrics, ws, admin).
    /// When set, SQL/metrics/WS require a matching bearer / `X-Api-Key`. Postgres remains authz SoT.
    #[arg(long, env = "HTTPGRES_API_KEYS", default_value = "")]
    pub api_keys: String,

    /// Comma-separated CIDRs of trusted reverse proxies. When set with
    /// `--trust-forwarded-headers`, only peers in these CIDRs may supply XFF / X-Real-IP.
    #[arg(long, env = "HTTPGRES_TRUSTED_PROXY_CIDRS", default_value = "")]
    pub trusted_proxy_cidrs: String,

    /// Comma-separated WebSocket `Origin` allowlist (e.g. `https://app.example`). Empty = allow all.
    #[arg(long, env = "HTTPGRES_WS_ALLOWED_ORIGINS", default_value = "")]
    pub ws_allowed_origins: String,

    /// Optional pepper for keyed credential identity digests (pool keys). Hex or raw string.
    #[arg(long, env = "HTTPGRES_CREDENTIAL_PEPPER")]
    pub credential_pepper: Option<String>,

    /// Optional separate listen address for `/metrics` (and `/health`/`/ready`). When set,
    /// `/metrics` is removed from the main listener.
    #[arg(long, env = "HTTPGRES_MGMT_LISTEN_ADDR")]
    pub mgmt_listen_addr: Option<String>,

    /// Emit structured audit log events (no SQL params / credentials).
    #[arg(long, env = "HTTPGRES_AUDIT_LOG", default_value_t = true)]
    pub audit_log: bool,

    /// Emit HTTP `Server-Timing` on successful SQL responses (disabled by default).
    #[arg(long, env = "HTTPGRES_SERVER_TIMING", default_value_t = false)]
    pub server_timing: bool,

    /// Always include microsecond stage fields in request timing logs.
    #[arg(long, env = "HTTPGRES_DETAILED_TIMING_LOGS", default_value_t = false)]
    pub detailed_timing_logs: bool,

    /// Sample rate (0–100) for detailed stage logs when detailed logs are off.
    #[arg(long, env = "HTTPGRES_DETAILED_TIMING_SAMPLE_PCT", default_value_t = 0)]
    pub detailed_timing_sample_pct: u8,

    /// Log when total request duration exceeds this threshold in µs (`0` = off).
    #[arg(long, env = "HTTPGRES_SLOW_REQUEST_US", default_value_t = 0)]
    pub slow_request_us: u64,

    /// Log when pool acquire wait exceeds this threshold in µs (`0` = off).
    #[arg(long, env = "HTTPGRES_SLOW_POOL_US", default_value_t = 0)]
    pub slow_pool_us: u64,

    /// Log when gateway-exclusive processing exceeds this threshold in µs (`0` = off).
    #[arg(long, env = "HTTPGRES_SLOW_GATEWAY_US", default_value_t = 0)]
    pub slow_gateway_us: u64,

    /// Log when response encoding exceeds this threshold in µs (`0` = off).
    #[arg(long, env = "HTTPGRES_SLOW_ENCODE_US", default_value_t = 0)]
    pub slow_encode_us: u64,

    /// Experimental: uncached one-shot queries use tokio-postgres `query_typed`
    /// (single Parse+Bind+Describe+Execute+Sync) and skip statement-cache insert.
    /// Cached hits remain on the prepared path. Default off.
    #[arg(long, env = "HTTPGRES_TYPED_ONESHOT", default_value_t = false)]
    pub typed_oneshot: bool,

    /// Max in-flight statement executes per HTTP batch on one connection.
    /// `1` = sequential (default); higher values pipeline Bind+Execute (max 32).
    #[arg(long, env = "HTTPGRES_BATCH_EXEC_PIPELINE_DEPTH", default_value_t = 1)]
    pub batch_exec_pipeline_depth: usize,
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

impl ServeArgs {
    pub fn listen_socket(&self) -> Result<SocketAddr, String> {
        self.listen_addr
            .parse()
            .map_err(|e| format!("invalid listen address {}: {e}", self.listen_addr))
    }

    pub fn is_loopback_listen(&self) -> bool {
        self.listen_socket()
            .map(|a| a.ip().is_loopback())
            .unwrap_or(false)
    }

    /// Resolve TLS mode or return a startup error when plain HTTP is not allowed.
    pub fn resolve_tls_mode(&self) -> Result<TlsMode, String> {
        let has_cert = self.tls_cert.is_some();
        let has_key = self.tls_key.is_some();
        if has_cert != has_key {
            return Err(
                "both --tls-cert/--tls-key (HTTPGRES_TLS_CERT/HTTPGRES_TLS_KEY) are required together"
                    .into(),
            );
        }
        if has_cert {
            return Ok(TlsMode::InProcess);
        }
        if self.tls_terminated_externally {
            return Ok(TlsMode::ExternallyTerminated);
        }
        if self.trusted_local || self.is_loopback_listen() {
            return Ok(TlsMode::TrustedLocal);
        }
        Err(
            "refusing to listen with plain HTTP on a non-loopback address without TLS. \
             Provide HTTPGRES_TLS_CERT + HTTPGRES_TLS_KEY, set HTTPGRES_TLS_TERMINATED_EXTERNALLY=true \
             behind a trusted reverse proxy / Cloudflare Tunnel, or set HTTPGRES_TRUSTED_LOCAL=true \
             for an explicitly trusted local deployment. See docs/tls.md and docs/threat-model.md."
                .into(),
        )
    }

    pub fn pool_idle_timeout(&self) -> Duration {
        Duration::from_secs(self.idle_timeout_secs)
    }

    pub fn pool_max_lifetime(&self) -> Duration {
        Duration::from_secs(self.max_lifetime_secs)
    }

    pub fn auth_failure_window(&self) -> Duration {
        Duration::from_secs(self.auth_failure_window_secs)
    }

    pub fn auth_lockout(&self) -> Duration {
        Duration::from_secs(self.auth_lockout_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ServeArgs {
        ServeArgs {
            listen_addr: "0.0.0.0:8080".into(),
            upstream_host: "127.0.0.1".into(),
            upstream_port: 5432,
            max_connections: 100,
            max_connections_per_pool: 8,
            max_pools: 64,
            max_pending_acquires_per_pool: 0,
            max_pending_acquires_global: 0,
            statement_timeout_ms: 30_000,
            acquire_timeout_ms: 5_000,
            connect_timeout_ms: 5_000,
            idle_timeout_secs: 30,
            max_lifetime_secs: 900,
            idle_cleanup_interval_secs: 15,
            revalidate_interval_secs: 300,
            max_batch_queries: 100,
            upstream_sslmode: "disable".into(),
            upstream_sslrootcert: None,
            max_request_bytes: 1024 * 1024,
            max_response_bytes: 4 * 1024 * 1024,
            max_ws_sessions: 128,
            ws_idle_timeout_ms: 300_000,
            ws_max_message_bytes: 16 * 1024 * 1024,
            log_format: "text".into(),
            tls_cert: None,
            tls_key: None,
            trusted_local: false,
            tls_terminated_externally: false,
            trust_forwarded_headers: false,
            auth_max_failures: 10,
            auth_failure_window_secs: 60,
            auth_lockout_secs: 60,
            auth_tracker_max_keys: 10_000,
            otel_endpoint: None,
            rate_limit_global_rps: 0,
            rate_limit_per_ip_rps: 0,
            rate_limit_per_identity_rps: 0,
            rate_limit_window_ms: 1_000,
            auth_max_concurrent: 32,
            api_keys: String::new(),
            trusted_proxy_cidrs: String::new(),
            ws_allowed_origins: String::new(),
            credential_pepper: None,
            mgmt_listen_addr: None,
            audit_log: true,
            server_timing: false,
            detailed_timing_logs: false,
            detailed_timing_sample_pct: 0,
            slow_request_us: 0,
            slow_pool_us: 0,
            slow_gateway_us: 0,
            slow_encode_us: 0,
            typed_oneshot: false,
            batch_exec_pipeline_depth: 1,
        }
    }

    #[test]
    fn refuses_plain_http_on_public_bind() {
        let args = base();
        let err = args.resolve_tls_mode().unwrap_err();
        assert!(err.contains("refusing"), "{err}");
    }

    #[test]
    fn loopback_is_trusted_local() {
        let mut args = base();
        args.listen_addr = "127.0.0.1:8080".into();
        assert_eq!(args.resolve_tls_mode().unwrap(), TlsMode::TrustedLocal);
    }

    #[test]
    fn external_termination_ok() {
        let mut args = base();
        args.tls_terminated_externally = true;
        assert_eq!(
            args.resolve_tls_mode().unwrap(),
            TlsMode::ExternallyTerminated
        );
    }

    #[test]
    fn in_process_requires_both_paths() {
        let mut args = base();
        args.tls_cert = Some(PathBuf::from("cert.pem"));
        assert!(args.resolve_tls_mode().is_err());
        args.tls_key = Some(PathBuf::from("key.pem"));
        assert_eq!(args.resolve_tls_mode().unwrap(), TlsMode::InProcess);
    }
}
