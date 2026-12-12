use std::time::Duration;

use httpgres_pool::{PoolConfig, PoolManager, UpstreamConfig};

use crate::config::Args;

pub struct AppState {
    pub pools: PoolManager,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub ready: bool,
}

impl AppState {
    pub fn from_args(args: &Args) -> Self {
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
            idle_timeout: Duration::from_secs(60),
            max_lifetime: Duration::from_secs(30 * 60),
            acquire_timeout: Duration::from_millis(args.acquire_timeout_ms),
            statement_timeout: Duration::from_millis(args.statement_timeout_ms),
        };
        Self {
            pools: PoolManager::new(upstream, pool_config),
            max_request_bytes: args.max_request_bytes,
            max_response_bytes: args.max_response_bytes,
            ready: true,
        }
    }
}
