//! Shared security helpers for HTTP/WS handlers.

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use httpgres_protocol::ParsedCredentials;

use crate::api_key::{ApiKeyError, ApiScope};
use crate::rate_limit::RateLimitDecision;
use crate::state::AppState;

pub fn apply_credential_pepper(creds: &mut ParsedCredentials, state: &AppState) {
    if let Some(pepper) = state.credential_pepper.as_deref() {
        creds.rekey_identity(Some(pepper.as_bytes()));
    }
}

pub fn require_api_key(
    state: &AppState,
    headers: &HeaderMap,
    scope: ApiScope,
) -> Result<(), axum::response::Response> {
    match state.api_keys.authorize(headers, scope) {
        Ok(()) => Ok(()),
        Err(ApiKeyError::Missing) => Err(json_auth_error(
            StatusCode::UNAUTHORIZED,
            "missing gateway API key",
            "28000",
        )),
        Err(ApiKeyError::Invalid) => Err(json_auth_error(
            StatusCode::UNAUTHORIZED,
            "invalid gateway API key",
            "28000",
        )),
        Err(ApiKeyError::Forbidden) => Err(json_auth_error(
            StatusCode::FORBIDDEN,
            "gateway API key lacks required scope",
            "42501",
        )),
    }
}

pub fn check_rate_limit(
    state: &AppState,
    ip: &str,
    username: Option<&str>,
) -> Result<(), axum::response::Response> {
    match state.rate_limiter.check(ip, username) {
        RateLimitDecision::Allow => Ok(()),
        RateLimitDecision::Limited { retry_after_secs } => {
            Err(rate_limited_response(retry_after_secs))
        }
    }
}

pub fn rate_limited_response(retry_after_secs: u64) -> axum::response::Response {
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        axum::Json(serde_json::json!({
            "message": "rate limit exceeded; try again later",
            "code": "54000"
        })),
    )
        .into_response();
    if let Ok(value) = HeaderValue::from_str(&retry_after_secs.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    insert_no_store(&mut response);
    response
}

pub fn auth_busy_response() -> axum::response::Response {
    metrics::counter!("httpgres_auth_rejected_total", "reason" => "concurrency").increment(1);
    let mut response = (
        StatusCode::SERVICE_UNAVAILABLE,
        axum::Json(serde_json::json!({
            "message": "too many concurrent authentication attempts",
            "code": "53300"
        })),
    )
        .into_response();
    insert_no_store(&mut response);
    response
}

pub fn json_auth_error(status: StatusCode, message: &str, code: &str) -> axum::response::Response {
    let mut response = (
        status,
        axum::Json(serde_json::json!({
            "message": message,
            "code": code
        })),
    )
        .into_response();
    insert_no_store(&mut response);
    response
}

pub fn insert_no_store(response: &mut axum::response::Response) {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
}

pub fn with_no_store(mut response: axum::response::Response) -> axum::response::Response {
    insert_no_store(&mut response);
    response
}
