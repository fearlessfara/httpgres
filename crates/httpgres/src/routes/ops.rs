use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;

use crate::api_key::ApiScope;
use crate::metrics as prom;
use crate::security::{insert_no_store, require_api_key};
use crate::state::AppState;

pub fn router(expose_metrics: bool) -> Router<Arc<AppState>> {
    let mut r = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready));
    if expose_metrics {
        r = r.route("/metrics", get(prom_metrics));
    }
    r
}

async fn health() -> impl IntoResponse {
    (StatusCode::OK, "ok")
}

async fn ready(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // Keep the gauge fresh for scrapers that only hit /ready.
    metrics::gauge!("httpgres_websocket_sessions").set(state.ws.active() as f64);
    if state.ready {
        (StatusCode::OK, "ready")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "not ready")
    }
}

async fn prom_metrics(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> axum::response::Response {
    // When API keys are configured, metrics require the `metrics` scope even on
    // the management listener (defense in depth; network isolation is still recommended).
    if let Err(resp) = require_api_key(&state, &headers, ApiScope::Metrics) {
        return resp;
    }
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        prom::render(),
    )
        .into_response();
    insert_no_store(&mut response);
    // Avoid caching scrapes in shared caches.
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
