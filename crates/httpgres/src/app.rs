use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::routes;
use crate::state::AppState;

pub fn router(state: Arc<AppState>) -> Router {
    let max_bytes = state.max_request_bytes;
    let timeout = state.pools.config().statement_timeout + Duration::from_secs(5);

    Router::new()
        .merge(routes::sql::router())
        .merge(routes::native::router())
        .merge(routes::ops::router())
        .layer(RequestBodyLimitLayer::new(max_bytes))
        .layer(TimeoutLayer::with_status_code(
            axum::http::StatusCode::GATEWAY_TIMEOUT,
            timeout,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
