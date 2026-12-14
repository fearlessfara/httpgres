use std::sync::Arc;
use std::time::Duration;

use httpgres_pool::{
    ConnectionBudget, PoolConfig, PoolManager, UpstreamConfig, UpstreamSslMode, UpstreamTls,
};

use crate::api_key::ApiKeyStore;
use crate::auth_limit::{AuthAbuseLimiter, AuthLimitConfig};
use crate::config::ServeArgs;
use crate::proxy_trust::{OriginAllowlist, TrustedProxies};
use crate::rate_limit::{AuthConcurrencyGate, RateLimitConfig, RateLimiter};
use crate::timing::TimingConfig;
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
    pub trusted_proxies: TrustedProxies,
    pub idle_cleanup_interval: Duration,
    pub rate_limiter: RateLimiter,
    pub auth_concurrency: AuthConcurrencyGate,
    pub api_keys: ApiKeyStore,
    pub ws_origins: OriginAllowlist,
    pub credential_pepper: Option<String>,
    pub audit_log: bool,
    /// When true, `/metrics` is served on the main listener.
    pub expose_metrics_on_main: bool,
    pub timing: TimingConfig,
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
            max_pending_acquires_per_pool: args.max_pending_acquires_per_pool,
            max_pending_acquires_global: args.max_pending_acquires_global,
            typed_oneshot: args.typed_oneshot,
            batch_exec_pipeline_depth: args.batch_exec_pipeline_depth.clamp(1, 32),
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
        let rate_limiter = RateLimiter::new(RateLimitConfig {
            global_rps: args.rate_limit_global_rps,
            per_ip_rps: args.rate_limit_per_ip_rps,
            per_identity_rps: args.rate_limit_per_identity_rps,
            window: Duration::from_millis(args.rate_limit_window_ms.max(1)),
            max_keys: args.auth_tracker_max_keys,
        });
        let api_keys = ApiKeyStore::parse(&args.api_keys).unwrap_or_else(|e| {
            panic!("invalid HTTPGRES_API_KEYS: {e}");
        });
        let trusted_proxies =
            TrustedProxies::parse(&args.trusted_proxy_cidrs).unwrap_or_else(|e| {
                panic!("invalid HTTPGRES_TRUSTED_PROXY_CIDRS: {e}");
            });
        let ws_origins = OriginAllowlist::parse(&args.ws_allowed_origins).unwrap_or_else(|e| {
            panic!("invalid HTTPGRES_WS_ALLOWED_ORIGINS: {e}");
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
            trusted_proxies,
            idle_cleanup_interval: Duration::from_secs(args.idle_cleanup_interval_secs),
            rate_limiter,
            auth_concurrency: AuthConcurrencyGate::new(args.auth_max_concurrent),
            api_keys,
            ws_origins,
            credential_pepper: args.credential_pepper.clone(),
            audit_log: args.audit_log,
            expose_metrics_on_main: args.mgmt_listen_addr.is_none(),
            timing: TimingConfig {
                server_timing: args.server_timing,
                detailed_logs: args.detailed_timing_logs,
                detailed_sample_pct: args.detailed_timing_sample_pct,
                slow_request_us: args.slow_request_us,
                slow_pool_us: args.slow_pool_us,
                slow_gateway_us: args.slow_gateway_us,
                slow_encode_us: args.slow_encode_us,
            },
        }
    }
}
