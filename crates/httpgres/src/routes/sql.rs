use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use httpgres_pool::{CancelOnDrop, ExecuteError, PoolError, QueryExecutor};
use httpgres_protocol::{
    neon_header_names, parse_connection_string, BatchOptions, NeonHeaders, NeonPayload,
};
use tracing::{info, info_span, warn, Instrument};

use crate::api_key::ApiScope;
use crate::audit::{self, AuditOutcome};
use crate::auth_limit::AuthCheck;
use crate::client_addr::ClientAddr;
use crate::security::{
    apply_credential_pepper, auth_busy_response, check_rate_limit, require_api_key, with_no_store,
};
use crate::state::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/sql", post(handle_sql))
}

async fn handle_sql(
    State(state): State<Arc<AppState>>,
    client: ClientAddr,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let span = info_span!(
        "httpgres.sql",
        otel.kind = "server",
        http.route = "/sql",
        client.ip = %client.ip,
    );
    handle_sql_inner(state, client, headers, body)
        .instrument(span)
        .await
}

async fn handle_sql_inner(
    state: Arc<AppState>,
    client: ClientAddr,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    let started = Instant::now();
    metrics::counter!("httpgres_requests_total", "endpoint" => "sql").increment(1);

    if let Err(resp) = require_api_key(&state, &headers, ApiScope::Sql) {
        audit::auth_event(
            state.audit_log,
            "/sql",
            &client.ip,
            "",
            AuditOutcome::Rejected,
            "api_key",
        );
        return resp;
    }

    if body.len() > state.max_request_bytes {
        return with_no_store(json_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request body too large",
            None,
        ));
    }

    let conn_header = headers
        .get(neon_header_names::CONNECTION_STRING)
        .and_then(|v| v.to_str().ok());
    let Some(conn_str) = conn_header else {
        return with_no_store(json_error(
            StatusCode::BAD_REQUEST,
            "missing Neon-Connection-String header",
            Some("28000"),
        ));
    };

    let mut creds = match parse_connection_string(conn_str) {
        Ok(c) => c,
        Err(e) => {
            // Never echo the connection string (contains password).
            warn!(error = %e, client_ip = %client.ip, "invalid connection string");
            return with_no_store(json_error(
                StatusCode::BAD_REQUEST,
                "invalid connection string",
                Some("28000"),
            ));
        }
    };
    apply_credential_pepper(&mut creds, &state);

    if let Err(resp) = check_rate_limit(&state, &client.ip, Some(&creds.username)) {
        audit::sql_event(
            state.audit_log,
            audit::SqlAudit {
                endpoint: "/sql",
                client_ip: &client.ip,
                username: &creds.username,
                database: &creds.database,
                outcome: AuditOutcome::RateLimited,
                duration_ms: started.elapsed().as_millis() as u64,
                error_code: Some("54000"),
            },
        );
        return resp;
    }

    match state.auth_limiter.check(&client.ip, &creds.username) {
        AuthCheck::Allow => {}
        AuthCheck::Locked { retry_after_secs } => {
            audit::auth_event(
                state.audit_log,
                "/sql",
                &client.ip,
                &creds.username,
                AuditOutcome::AuthLocked,
                "lockout",
            );
            return with_no_store(locked_response(retry_after_secs));
        }
    }

    let neon_headers = match NeonHeaders::from_header_map(&headers) {
        Ok(h) => h,
        Err(e) => return with_no_store(json_error(StatusCode::BAD_REQUEST, &e, None)),
    };

    let payload: NeonPayload = match serde_json::from_slice(&body) {
        Ok(p) => p,
        Err(e) => {
            return with_no_store(json_error(
                StatusCode::BAD_REQUEST,
                &format!("invalid JSON body: {e}"),
                None,
            ));
        }
    };

    let _auth_permit = match state.auth_concurrency.try_acquire() {
        Some(p) => p,
        None => {
            audit::auth_event(
                state.audit_log,
                "/sql",
                &client.ip,
                &creds.username,
                AuditOutcome::Rejected,
                "auth_concurrency",
            );
            return auth_busy_response();
        }
    };

    let mut client_pg = match state.pools.acquire(&creds).await {
        Ok(c) => {
            state
                .auth_limiter
                .record_success(&client.ip, &creds.username);
            c
        }
        Err(e) => {
            if matches!(e, PoolError::AuthFailed) {
                let check = state
                    .auth_limiter
                    .record_failure(&client.ip, &creds.username);
                if let AuthCheck::Locked { retry_after_secs } = check {
                    audit::auth_event(
                        state.audit_log,
                        "/sql",
                        &client.ip,
                        &creds.username,
                        AuditOutcome::AuthLocked,
                        "lockout",
                    );
                    return with_no_store(locked_response(retry_after_secs));
                }
            }
            let err = ExecuteError::from(e);
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/sql",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Error,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error_code: err.to_neon_error().1.code.as_deref(),
                },
            );
            return with_no_store(neon_err_response(err));
        }
    };
    drop(_auth_permit);

    let deadline = state.pools.config().statement_timeout;
    let tls = state.pools.upstream().tls.clone();
    let mut cancel_guard = CancelOnDrop::arm(client_pg.cancel_token(), tls.clone());

    let result = match payload {
        NeonPayload::Single(q) => {
            let array_mode = q.array_mode.unwrap_or(neon_headers.array_mode);
            QueryExecutor::execute_one_with_deadline(
                &mut client_pg,
                &q.query,
                &q.pg_params(),
                array_mode,
                neon_headers.raw_text_output,
                state.max_response_bytes,
                false, // Neon path only needs JSON bytes
                deadline,
                &tls,
            )
            .await
            .map(|r| r.json)
        }
        NeonPayload::Batch(batch) => {
            let options = BatchOptions {
                isolation_level: neon_headers.isolation_level,
                read_only: neon_headers.read_only,
                deferrable: neon_headers.deferrable,
            };
            QueryExecutor::execute_batch_with_deadline(
                &mut client_pg,
                &batch.queries,
                &options,
                neon_headers.array_mode,
                neon_headers.raw_text_output,
                state.max_response_bytes,
                state.max_batch_queries,
                false, // Neon path only needs JSON bytes
                deadline,
                &tls,
            )
            .await
            .map(|r| r.json)
        }
    };
    cancel_guard.disarm();

    let elapsed = started.elapsed();
    metrics::histogram!("httpgres_request_duration_seconds", "endpoint" => "sql")
        .record(elapsed.as_secs_f64());

    match result {
        Ok(body) => {
            info!(
                database = %creds.database,
                user = %creds.username,
                client_ip = %client.ip,
                duration_ms = elapsed.as_millis() as u64,
                "sql ok"
            );
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/sql",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Ok,
                    duration_ms: elapsed.as_millis() as u64,
                    error_code: None,
                },
            );
            with_no_store(
                (StatusCode::OK, [("content-type", "application/json")], body).into_response(),
            )
        }
        Err(err) => {
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/sql",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Error,
                    duration_ms: elapsed.as_millis() as u64,
                    error_code: err.to_neon_error().1.code.as_deref(),
                },
            );
            with_no_store(neon_err_response(err))
        }
    }
}

fn locked_response(retry_after_secs: u64) -> axum::response::Response {
    metrics::counter!("httpgres_auth_rejected_total", "reason" => "lockout").increment(1);
    let body = httpgres_protocol::NeonErrorBody {
        message: "too many authentication failures; try again later".into(),
        code: Some("28000".into()),
        ..Default::default()
    };
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        [("content-type", "application/json")],
        serde_json::to_vec(&body).unwrap_or_default(),
    )
        .into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after_secs.to_string()) {
        response
            .headers_mut()
            .insert(axum::http::header::RETRY_AFTER, value);
    }
    response
}

fn neon_err_response(err: ExecuteError) -> axum::response::Response {
    let (status, body) = err.to_neon_error();
    metrics::counter!("httpgres_errors_total").increment(1);
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
        [("content-type", "application/json")],
        serde_json::to_vec(&body).unwrap_or_default(),
    )
        .into_response()
}

fn json_error(status: StatusCode, message: &str, code: Option<&str>) -> axum::response::Response {
    let body = httpgres_protocol::NeonErrorBody {
        message: message.to_string(),
        code: code.map(str::to_string),
        ..Default::default()
    };
    (
        status,
        [("content-type", "application/json")],
        serde_json::to_vec(&body).unwrap_or_default(),
    )
        .into_response()
}
