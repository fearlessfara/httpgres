//! HTTPgres server library (used by the binary and integration tests).

pub mod api_key;
pub mod app;
pub mod audit;
pub mod auth_limit;
pub mod client_addr;
pub mod config;
pub mod metrics;
pub mod otel;
pub mod proxy_trust;
pub mod rate_limit;
pub mod routes;
pub mod security;
pub mod state;
pub mod timing;
pub mod ws;

pub use config::{Args, BridgeArgs, Cli, Command, ServeArgs};
pub use state::AppState;
pub use timing::TimingConfig;
