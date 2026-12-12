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
        .merge(routes::ops::router())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
