use std::sync::Arc;
use std::time::Duration;

use httpgres_pool::{
    ConnectionBudget, PoolConfig, PoolManager, UpstreamConfig, UpstreamSslMode, UpstreamTls,
};

use crate::auth_limit::{AuthAbuseLimiter, AuthLimitConfig};
use crate::config::ServeArgs;
use crate::ws::WsSessionManager;

pub struct AppState {
    pub pools: PoolManager,
    pub ws: Arc<WsSessionManager>,
    pub budget: ConnectionBudget,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub max_batch_queries: usize,
    pub ready: bool,
    pub auth_limiter: AuthAbuseLimiter,
    pub trust_forwarded_headers: bool,
    pub idle_cleanup_interval: Duration,
}

impl AppState {
    pub fn from_args(args: &ServeArgs) -> Self {
        let ssl_mode = UpstreamSslMode::parse(&args.upstream_sslmode).unwrap_or_else(|e| {
            tracing::error!(error = %e, "invalid upstream sslmode; refusing to start with TLS misconfig");
            // Fall back to disable only when explicitly unparsable would be unsafe in
            // production; panic at startup instead so ops notice.
            panic!("invalid HTTPGRES_UPSTREAM_SSLMODE: {e}");
        });
        let tls = UpstreamTls::from_mode(ssl_mode, args.upstream_sslrootcert.as_deref())
            .unwrap_or_else(|e| panic!("upstream TLS config error: {e}"));
        let upstream = UpstreamConfig {
            host: args.upstream_host.clone(),
            port: args.upstream_port,
            connect_timeout: Duration::from_millis(args.connect_timeout_ms),
            application_name: "httpgres".into(),
            tls,
        };
        let pool_config = PoolConfig {
            max_pools: args.max_pools,
            max_connections_per_pool: args.max_connections_per_pool,
            max_connections_global: args.max_connections,
            idle_timeout: args.pool_idle_timeout(),
            max_lifetime: args.pool_max_lifetime(),
            acquire_timeout: Duration::from_millis(args.acquire_timeout_ms),
            statement_timeout: Duration::from_millis(args.statement_timeout_ms),
            revalidate_interval: Duration::from_secs(args.revalidate_interval_secs),
            max_cached_statements: 64,
        };
        // Unified physical upstream budget for HTTP pools + WebSocket pins.
        let budget = ConnectionBudget::new(args.max_connections);
        let pools = PoolManager::with_budget(upstream, pool_config, budget.clone());
        let ws = Arc::new(WsSessionManager::new(
            args.max_ws_sessions,
            Duration::from_millis(args.ws_idle_timeout_ms),
            Duration::from_millis(args.connect_timeout_ms),
            args.ws_max_message_bytes,
            budget.clone(),
        ));
        let auth_limiter = AuthAbuseLimiter::new(AuthLimitConfig {
            max_failures: args.auth_max_failures,
            window: args.auth_failure_window(),
            lockout: args.auth_lockout(),
            max_keys: args.auth_tracker_max_keys,
        });
        Self {
            pools,
            ws,
            budget,
            max_request_bytes: args.max_request_bytes,
            max_response_bytes: args.max_response_bytes,
            max_batch_queries: args.max_batch_queries,
            ready: true,
            auth_limiter,
            trust_forwarded_headers: args.trust_forwarded_headers,
            idle_cleanup_interval: Duration::from_secs(args.idle_cleanup_interval_secs),
        }
    }
}
