//! Integration tests for `httpgres-client` against a real local gateway + Postgres.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use httpgres::config::Args;
use httpgres::state::AppState;
use httpgres_client::{BatchOptions, Client, IsolationLevel};
use serde_json::json;

fn test_args(port: u16) -> Args {
    Args {
        listen_addr: format!("127.0.0.1:{port}"),
        upstream_host: std::env::var("HTTPGRES_TEST_PG_HOST")
            .unwrap_or_else(|_| "127.0.0.1".into()),
        upstream_port: std::env::var("HTTPGRES_TEST_PG_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(5432),
        max_connections: 20,
        max_connections_per_pool: 4,
        max_pools: 16,
        max_pending_acquires_per_pool: 0,
        max_pending_acquires_global: 0,
        statement_timeout_ms: 10_000,
        acquire_timeout_ms: 5_000,
        connect_timeout_ms: 5_000,
        idle_timeout_secs: 30,
        max_lifetime_secs: 900,
        idle_cleanup_interval_secs: 15,
        revalidate_interval_secs: 300,
        max_batch_queries: 100,
        upstream_sslmode: "disable".into(),
        upstream_sslrootcert: None,
        max_request_bytes: 1_048_576,
        max_response_bytes: 1_048_576,
        max_ws_sessions: 32,
        ws_idle_timeout_ms: 60_000,
        ws_max_message_bytes: 1_048_576,
        log_format: "text".into(),
        tls_cert: None,
        tls_key: None,
        trusted_local: true,
        tls_terminated_externally: false,
        trust_forwarded_headers: false,
        auth_max_failures: 10,
        auth_failure_window_secs: 60,
        auth_lockout_secs: 60,
        auth_tracker_max_keys: 10_000,
        otel_endpoint: None,
        rate_limit_global_rps: 0,
        rate_limit_per_ip_rps: 0,
        rate_limit_per_identity_rps: 0,
        rate_limit_window_ms: 1_000,
        auth_max_concurrent: 32,
        api_keys: String::new(),
        trusted_proxy_cidrs: String::new(),
        ws_allowed_origins: String::new(),
        credential_pepper: None,
        mgmt_listen_addr: None,
        audit_log: true,
        server_timing: false,
        detailed_timing_logs: false,
        detailed_timing_sample_pct: 0,
        slow_request_us: 0,
        slow_pool_us: 0,
        slow_gateway_us: 0,
        slow_encode_us: 0,
        typed_oneshot: false,
        batch_exec_pipeline_depth: 1,
    }
}

async fn spawn_server() -> String {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr: SocketAddr = listener.local_addr().unwrap();
    let args = test_args(addr.port());
    let state = Arc::new(AppState::from_args(&args));
    let app = httpgres::app::router(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    format!("http://{addr}")
}

fn conn(user: &str, pass: &str, db: &str) -> String {
    let host = std::env::var("HTTPGRES_TEST_PG_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    format!("postgresql://{user}:{pass}@{host}/{db}")
}

#[tokio::test]
async fn query_params_and_types() {
    let base = spawn_server().await;
    let client = Client::builder(conn("httpgres_a", "password_a", "db_a"))
        .endpoint(&base)
        .build()
        .await
        .unwrap();

    let result = client
        .query(
            "SELECT $1::int AS n, $2::text AS t, $3::bool AS b",
            &[json!(42), json!("hello"), json!(true)],
        )
        .await
        .unwrap();

    assert_eq!(result.command, "SELECT");
    assert_eq!(result.rows[0]["n"], json!(42));
    assert_eq!(result.rows[0]["t"], json!("hello"));
    assert_eq!(result.rows[0]["b"], json!(true));
}

#[tokio::test]
async fn atomic_batch_and_sqlstate() {
    let base = spawn_server().await;
    let client = Client::builder(conn("httpgres_a", "password_a", "db_a"))
        .endpoint(&base)
        .build()
        .await
        .unwrap();

    client
        .query(
            "CREATE TABLE IF NOT EXISTS client_batch(id int primary key)",
            &[],
        )
        .await
        .unwrap();
    client.query("TRUNCATE client_batch", &[]).await.unwrap();

    let results = client
        .batch(
            &[
                ("INSERT INTO client_batch(id) VALUES ($1)", vec![json!(1)]),
                ("INSERT INTO client_batch(id) VALUES ($1)", vec![json!(2)]),
                ("SELECT id FROM client_batch ORDER BY id", vec![]),
            ],
            &BatchOptions {
                isolation_level: Some(IsolationLevel::ReadCommitted),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(results.len(), 3);
    assert_eq!(results[2].rows.len(), 2);

    let err = client
        .query("SELECT * FROM definitely_missing_table_xyz", &[])
        .await
        .unwrap_err();
    assert_eq!(err.sqlstate(), Some("42P01"));
}

#[tokio::test]
async fn wrong_password_rejected() {
    let base = spawn_server().await;
    let client = Client::builder(conn("httpgres_a", "password_a", "db_a"))
        .endpoint(&base)
        .build()
        .await
        .unwrap();
    client.query("SELECT 1", &[]).await.unwrap();

    let bad = Client::builder(conn("httpgres_a", "wrong-password", "db_a"))
        .endpoint(&base)
        .build()
        .await
        .unwrap();
    let err = bad.query("SELECT 1", &[]).await.unwrap_err();
    assert!(err.sqlstate().is_some() || matches!(err, httpgres_client::Error::Db(_)));
}
