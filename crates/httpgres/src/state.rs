use std::sync::Arc;
use std::time::Duration;

use httpgres_pool::{PoolConfig, PoolManager, UpstreamConfig};

use crate::auth_limit::{AuthAbuseLimiter, AuthLimitConfig};
use crate::config::ServeArgs;
use crate::ws::WsSessionManager;

pub struct AppState {
    pub pools: PoolManager,
    pub ws: Arc<WsSessionManager>,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub ready: bool,
    pub auth_limiter: AuthAbuseLimiter,
    pub trust_forwarded_headers: bool,
    pub idle_cleanup_interval: Duration,
}

impl AppState {
    pub fn from_args(args: &ServeArgs) -> Self {
        let upstream = UpstreamConfig {
            host: args.upstream_host.clone(),
            port: args.upstream_port,
            connect_timeout: Duration::from_millis(args.connect_timeout_ms),
            application_name: "httpgres".into(),
        };
        let pool_config = PoolConfig {
            max_pools: args.max_pools,
            max_connections_per_pool: args.max_connections_per_pool,
            max_connections_global: args.max_connections,
            idle_timeout: args.pool_idle_timeout(),
            max_lifetime: args.pool_max_lifetime(),
            acquire_timeout: Duration::from_millis(args.acquire_timeout_ms),
            statement_timeout: Duration::from_millis(args.statement_timeout_ms),
        };
        let ws = Arc::new(WsSessionManager::new(
            args.max_ws_sessions,
            Duration::from_millis(args.ws_idle_timeout_ms),
            Duration::from_millis(args.connect_timeout_ms),
            args.ws_max_message_bytes,
        ));
        let auth_limiter = AuthAbuseLimiter::new(AuthLimitConfig {
            max_failures: args.auth_max_failures,
            window: args.auth_failure_window(),
            lockout: args.auth_lockout(),
            max_keys: args.auth_tracker_max_keys,
        });
        Self {
            pools: PoolManager::new(upstream, pool_config),
            ws,
            max_request_bytes: args.max_request_bytes,
            max_response_bytes: args.max_response_bytes,
            ready: true,
            auth_limiter,
            trust_forwarded_headers: args.trust_forwarded_headers,
            idle_cleanup_interval: Duration::from_secs(args.idle_cleanup_interval_secs),
        }
    }
}
