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
    parse_basic_auth, parse_connection_string, BatchOptions, CredentialIdentity, IsolationLevel,
    NativeQueryRequest, NeonQuery, ParsedCredentials,
};
use tracing::{info_span, Instrument};

use crate::api_key::ApiScope;
use crate::audit::{self, AuditOutcome};
use crate::auth_limit::AuthCheck;
use crate::client_addr::ClientAddr;
use crate::security::{
    apply_credential_pepper, auth_busy_response, check_rate_limit, require_api_key, with_no_store,
};
use crate::state::AppState;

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
    metrics::counter!("httpgres_requests_total", "endpoint" => "v1_query").increment(1);

    if let Err(resp) = require_api_key(&state, &headers, ApiScope::Sql) {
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

    if body.len() > state.max_request_bytes {
        return with_no_store(
            (
                StatusCode::PAYLOAD_TOO_LARGE,
                axum::Json(serde_json::json!({"message":"request body too large"})),
            )
                .into_response(),
        );
    }

    let mut creds = match credentials_from_headers(&headers) {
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
    };
    apply_credential_pepper(&mut creds, &state);

    if let Err(resp) = check_rate_limit(&state, &client.ip, Some(&creds.username)) {
        audit::sql_event(
            state.audit_log,
            audit::SqlAudit {
                endpoint: "/v1/query",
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
                "/v1/query",
                &client.ip,
                &creds.username,
                AuditOutcome::AuthLocked,
                "lockout",
            );
            return with_no_store(locked_response(retry_after_secs));
        }
    }

    let req: NativeQueryRequest = match serde_json::from_slice(&body) {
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
    if let Some(db) = req.database.clone() {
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

    let mut pg = match state.pools.acquire(&creds).await {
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
                    return with_no_store(locked_response(retry_after_secs));
                }
            }
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/v1/query",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Error,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error_code: None,
                },
            );
            return with_no_store(neon_like(ExecuteError::from(e)));
        }
    };
    drop(_auth_permit);

    let deadline = state.pools.config().statement_timeout;
    let tls = state.pools.upstream().tls.clone();
    let mut cancel_guard = CancelOnDrop::arm(pg.cancel_token(), tls.clone());

    let result = if let Some(queries) = &req.queries {
        let neon_queries: Vec<NeonQuery> = queries
            .iter()
            .map(|q| NeonQuery {
                query: q.query.clone(),
                params: q.params.clone(),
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
            deadline,
            &tls,
        )
        .await
        .map(|batch| {
            serde_json::json!({
                "results": batch.results.iter().map(|r| {
                    serde_json::json!({
                        "rows": object_rows(r),
                        "rowCount": r.row_count,
                        "command": r.command,
                        "fields": r.fields,
                    })
                }).collect::<Vec<_>>()
            })
        })
    } else if let Some(query) = &req.query {
        QueryExecutor::execute_one_with_deadline(
            &mut pg,
            query,
            &req.pg_params(),
            false,
            false,
            state.max_response_bytes,
            deadline,
            &tls,
        )
        .await
        .map(|r| {
            serde_json::json!({
                "rows": object_rows(&r.result),
                "rowCount": r.result.row_count,
                "command": r.result.command,
                "fields": r.result.fields,
            })
        })
    } else {
        return with_no_store(
            (
                StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"message":"query or queries required"})),
            )
                .into_response(),
        );
    };
    cancel_guard.disarm();

    metrics::histogram!("httpgres_request_duration_seconds", "endpoint" => "v1_query")
        .record(started.elapsed().as_secs_f64());

    match result {
        Ok(value) => {
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/v1/query",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Ok,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error_code: None,
                },
            );
            with_no_store((StatusCode::OK, axum::Json(value)).into_response())
        }
        Err(err) => {
            audit::sql_event(
                state.audit_log,
                audit::SqlAudit {
                    endpoint: "/v1/query",
                    client_ip: &client.ip,
                    username: &creds.username,
                    database: &creds.database,
                    outcome: AuditOutcome::Error,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error_code: None,
                },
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

fn object_rows(r: &httpgres_protocol::NeonQueryResult) -> serde_json::Value {
    if r.row_as_array {
        // Convert array rows to objects using field names.
        let rows: Vec<serde_json::Value> = r
            .rows
            .iter()
            .map(|row| match row {
                serde_json::Value::Array(arr) => {
                    let mut map = serde_json::Map::new();
                    for (i, field) in r.fields.iter().enumerate() {
                        map.insert(
                            field.name.clone(),
                            arr.get(i).cloned().unwrap_or(serde_json::Value::Null),
                        );
                    }
                    serde_json::Value::Object(map)
                }
                other => other.clone(),
            })
            .collect();
        serde_json::Value::Array(rows)
    } else {
        serde_json::Value::Array(r.rows.clone())
    }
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
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
        axum::Json(body),
    )
        .into_response()
}

#[allow(dead_code)]
fn _iso(_: IsolationLevel) {}
