use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use httpgres_pool::{CancelOnDrop, ExecuteError, PoolError, QueryExecutor, ResponseFormat};
use httpgres_protocol::{
    parse_basic_auth, parse_connection_string, BatchOptions, CredentialIdentity, IsolationLevel,
    NativeQueryRequest, NeonQuery, ParsedCredentials,
};
use tracing::{info_span, Instrument};

use crate::api_key::ApiScope;
use crate::audit::{self, AuditOutcome, SqlAudit};
use crate::auth_limit::AuthCheck;
use crate::client_addr::ClientAddr;
use crate::security::{
    apply_credential_pepper, auth_busy_response, check_rate_limit, require_api_key, with_no_store,
};
use crate::state::AppState;
use crate::timing::{self, RequestTiming, ScopeTimer, SERVER_TIMING};

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/query", post(handle_query))
}

async fn handle_query(
    State(state): State<Arc<AppState>>,
    client: ClientAddr,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let span = info_span!(
        "httpgres.v1_query",
        otel.kind = "server",
        http.route = "/v1/query",
        client.ip = %client.ip,
    );
    handle_query_inner(state, client, headers, body)
        .instrument(span)
        .await
}

async fn handle_query_inner(
    state: Arc<AppState>,
    client: ClientAddr,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    let started = Instant::now();
    let mut timing = RequestTiming {
        request_bytes: body.len() as u64,
        ..Default::default()
    };
    metrics::counter!("httpgres_requests_total", "endpoint" => "v1_query").increment(1);

    {
        let auth_timer = ScopeTimer::start();
        if let Err(resp) = require_api_key(&state, &headers, ApiScope::Sql) {
            timing.record_auth(auth_timer.elapsed());
            audit::auth_event(
                state.audit_log,
                "/v1/query",
                &client.ip,
                "",
                AuditOutcome::Rejected,
                "api_key",
            );
            return resp;
        }
        timing.record_auth(auth_timer.elapsed());
    }

    if body.len() > state.max_request_bytes {
        return with_no_store(
            (
                StatusCode::PAYLOAD_TOO_LARGE,
                axum::Json(serde_json::json!({"message":"request body too large"})),
            )
                .into_response(),
        );
    }

    let mut creds = {
        let auth_timer = ScopeTimer::start();
        let result = credentials_from_headers(&headers);
        timing.record_auth(auth_timer.elapsed());
        match result {
            Ok(c) => c,
            Err(msg) => {
                return with_no_store(
                    (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(serde_json::json!({"message": msg, "code": "28000"})),
                    )
                        .into_response(),
                );
            }
        }
    };
    apply_credential_pepper(&mut creds, &state);

    {
        let rl_timer = ScopeTimer::start();
        let rl = check_rate_limit(&state, &client.ip, Some(&creds.username));
        timing.rate_limit_us = timing
            .rate_limit_us
            .saturating_add(timing::as_us(rl_timer.elapsed()));
        if let Err(resp) = rl {
            let duration_us = timing::as_us(started.elapsed());
            audit::sql_event(
                state.audit_log,
                SqlAudit::basic(
                    "/v1/query",
                    &client.ip,
                    &creds.username,
                    &creds.database,
                    AuditOutcome::RateLimited,
                    duration_us,
                    Some("54000"),
                ),
            );
            return resp;
        }
    }

    {
        let auth_timer = ScopeTimer::start();
        let check = state.auth_limiter.check(&client.ip, &creds.username);
        timing.record_auth(auth_timer.elapsed());
        match check {
            AuthCheck::Allow => {}
            AuthCheck::Locked { retry_after_secs } => {
                audit::auth_event(
                    state.audit_log,
                    "/v1/query",
                    &client.ip,
                    &creds.username,
                    AuditOutcome::AuthLocked,
                    "lockout",
                );
                return with_no_store(locked_response(retry_after_secs));
            }
        }
    }

    let mut req: NativeQueryRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            return with_no_store(
                (
                    StatusCode::BAD_REQUEST,
                    axum::Json(serde_json::json!({"message": format!("invalid JSON: {e}")})),
                )
                    .into_response(),
            );
        }
    };

    // Optional database override from body.
    if let Some(db) = req.database.take() {
        creds.database = db;
    }

    let isolation = match req.isolation() {
        Some(Ok(level)) => Some(level),
        Some(Err(e)) => {
            return with_no_store(
                (
                    StatusCode::BAD_REQUEST,
                    axum::Json(serde_json::json!({"message": e})),
                )
                    .into_response(),
            );
        }
        None => None,
    };

    if req.queries.is_none() && req.query.is_none() {
        return with_no_store(
            (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"message":"query or queries required"})),
            )
                .into_response(),
        );
    }
    let _auth_permit = match state.auth_concurrency.try_acquire() {
        Some(p) => p,
        None => {
            audit::auth_event(
                state.audit_log,
                "/v1/query",
                &client.ip,
                &creds.username,
                AuditOutcome::Rejected,
                "auth_concurrency",
            );
            return auth_busy_response();
        }
    };

    let acquire_started = Instant::now();
    let mut pg = match state.pools.acquire(&creds).await {
        Ok(c) => {
            timing.record_pool_acquire(acquire_started.elapsed());
            state
                .auth_limiter
                .record_success(&client.ip, &creds.username);
            c
        }
        Err(e) => {
            timing.record_pool_acquire(acquire_started.elapsed());
            if matches!(e, PoolError::AuthFailed) {
                let check = state
                    .auth_limiter
                    .record_failure(&client.ip, &creds.username);
                if let AuthCheck::Locked { retry_after_secs } = check {
                    return with_no_store(locked_response(retry_after_secs));
                }
            }
            let total = started.elapsed();
            timing.finalize_gateway_estimate(total);
            timing.record_histograms("v1_query", total);
            let duration_us = timing::as_us(total);
            timing::maybe_log_request_timing(
                &state.timing,
                &timing,
                "/v1/query",
                duration_us,
                "error",
            );
            audit::sql_event(
                state.audit_log,
                SqlAudit::basic(
                    "/v1/query",
                    &client.ip,
                    &creds.username,
                    &creds.database,
                    AuditOutcome::Error,
                    duration_us,
                    None,
                )
                .with_timing(&timing),
            );
            return with_no_store(neon_like(ExecuteError::from(e)));
        }
    };
    drop(_auth_permit);

    let deadline = state.pools.config().statement_timeout;
    let tls = state.pools.upstream().tls.clone();
    let mut cancel_guard = CancelOnDrop::arm(pg.cancel_token(), tls.clone());

    let result = timing
        .execute(&state.timing, async {
            if let Some(queries) = req.queries.take() {
                let neon_queries: Vec<NeonQuery> = queries
                    .into_iter()
                    .map(|q| NeonQuery {
                        query: q.query,
                        params: q.params,
                        array_mode: Some(false),
                    })
                    .collect();
                let options = BatchOptions {
                    isolation_level: isolation,
                    read_only: req.read_only,
                    deferrable: req.deferrable,
                };
                QueryExecutor::execute_batch_with_deadline(
                    &mut pg,
                    &neon_queries,
                    &options,
                    false,
                    false,
                    state.max_response_bytes,
                    state.max_batch_queries,
                    ResponseFormat::Native,
                    deadline,
                    &tls,
                )
                .await
                .map(|batch| batch.json)
            } else if let Some(query) = &req.query {
                QueryExecutor::execute_one_with_deadline(
                    &mut pg,
                    query,
                    &req.pg_params(),
                    false,
                    false,
                    state.max_response_bytes,
                    ResponseFormat::Native,
                    deadline,
                    &tls,
                )
                .await
                .map(|r| r.json)
            } else {
                unreachable!("validated query")
            }
        })
        .await;
    cancel_guard.disarm();

    let total = started.elapsed();
    let duration_us = timing::as_us(total);

    match result {
        Ok(body) => {
            timing.response_bytes = body.len() as u64;
            timing.finalize_gateway_estimate(total);
            timing.record_histograms("v1_query", total);
            timing::maybe_log_request_timing(
                &state.timing,
                &timing,
                "/v1/query",
                duration_us,
                "ok",
            );
            audit::sql_event(
                state.audit_log,
                SqlAudit::basic(
                    "/v1/query",
                    &client.ip,
                    &creds.username,
                    &creds.database,
                    AuditOutcome::Ok,
                    duration_us,
                    None,
                )
                .with_timing(&timing),
            );
            let mut response = with_no_store(
                (StatusCode::OK, [("content-type", "application/json")], body).into_response(),
            );
            if state.timing.server_timing {
                if let Some(value) = timing.server_timing_value() {
                    response.headers_mut().insert(SERVER_TIMING.clone(), value);
                }
            }
            response
        }
        Err(err) => {
            timing.finalize_gateway_estimate(total);
            timing.record_histograms("v1_query", total);
            timing::maybe_log_request_timing(
                &state.timing,
                &timing,
                "/v1/query",
                duration_us,
                "error",
            );
            audit::sql_event(
                state.audit_log,
                SqlAudit::basic(
                    "/v1/query",
                    &client.ip,
                    &creds.username,
                    &creds.database,
                    AuditOutcome::Error,
                    duration_us,
                    None,
                )
                .with_timing(&timing),
            );
            with_no_store(neon_like(err))
        }
    }
}

fn locked_response(retry_after_secs: u64) -> axum::response::Response {
    metrics::counter!("httpgres_auth_rejected_total", "reason" => "lockout").increment(1);
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        axum::Json(serde_json::json!({
            "message": "too many authentication failures; try again later",
            "code": "28000"
        })),
    )
        .into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after_secs.to_string()) {
        response
            .headers_mut()
            .insert(axum::http::header::RETRY_AFTER, value);
    }
    response
}

fn credentials_from_headers(headers: &HeaderMap) -> Result<ParsedCredentials, &'static str> {
    if let Some(conn) = headers
        .get("x-httpgres-connection-string")
        .and_then(|v| v.to_str().ok())
    {
        return parse_connection_string(conn).map_err(|_| "invalid connection string");
    }

    let auth = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing Authorization")?;

    // When gateway API keys use Bearer, Postgres creds must come from the
    // connection-string header — don't treat Bearer as Basic.
    if auth.to_ascii_lowercase().starts_with("bearer ") {
        return Err(
            "missing X-HTTPgres-Connection-String (Bearer is reserved for gateway API keys)",
        );
    }

    let (username, password) = parse_basic_auth(auth).map_err(|_| "invalid basic auth")?;
    let database = headers
        .get("x-httpgres-database")
        .and_then(|v| v.to_str().ok())
        .ok_or("missing X-HTTPgres-Database")?;

    let identity = CredentialIdentity::from_password(&password);
    Ok(ParsedCredentials {
        username,
        password,
        database: database.to_string(),
        identity,
    })
}

fn neon_like(err: ExecuteError) -> axum::response::Response {
    let (status, body) = err.to_neon_error();
    let mut response = (
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
        axum::Json(body),
    )
        .into_response();
    if matches!(err, ExecuteError::Pool(PoolError::AcquireOverloaded)) {
        if let Ok(value) = axum::http::HeaderValue::from_str("1") {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, value);
        }
    }
    response
}

#[allow(dead_code)]
fn _iso(_: IsolationLevel) {}
