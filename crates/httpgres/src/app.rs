use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::routes;
use crate::state::AppState;
use crate::ws;

pub fn router(state: Arc<AppState>) -> Router {
    let max_bytes = state.max_request_bytes;
    // Outer HTTP timeout slightly above statement timeout for cleanup.
    let timeout = state.pools.config().statement_timeout + Duration::from_secs(5);

    // HTTP SQL routes get body limits + timeouts. WebSocket routes must not —
    // TimeoutLayer would tear down long-lived sessions.
    let http_sql = Router::new()
        .merge(routes::sql::router())
        .merge(routes::native::router())
        .layer(RequestBodyLimitLayer::new(max_bytes))
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::GATEWAY_TIMEOUT,
            timeout,
        ));

    Router::new()
        .merge(ws::router())
        .merge(http_sql)
        .merge(routes::ops::router(state.expose_metrics_on_main))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Management listener: health + ready + metrics only.
pub fn mgmt_router(state: Arc<AppState>) -> Router {
    Router::new()
        .merge(routes::ops::router(true))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Spawn periodic idle-pool cleanup. Safe to call once per process.
pub fn spawn_idle_cleanup(state: Arc<AppState>) {
    let interval = state.idle_cleanup_interval;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let removed = state.pools.cleanup_idle().await;
            if removed > 0 {
                tracing::debug!(removed, "idle pool cleanup");
                metrics::counter!("httpgres_idle_cleanup_total").increment(removed as u64);
            }
        }
    });
}
