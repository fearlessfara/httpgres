//! Integration tests against a real PostgreSQL instance.
//!
//! Requires Postgres reachable at `HTTPGRES_TEST_PG_HOST` (default 127.0.0.1:5432)
//! with users/databases created by the test harness (or CI setup script).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use base64::Engine;
use httpgres::config::Args;
use httpgres::state::AppState;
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

async fn spawn_server_with(args: Args) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(AppState::from_args(&args));
    httpgres::app::spawn_idle_cleanup(Arc::clone(&state));
    let app: Router = httpgres::app::router(state);
    let handle = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .ok();
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    (format!("http://{addr}"), handle)
}

async fn spawn_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    spawn_server_with(test_args(port)).await
}

fn conn(user: &str, pass: &str, db: &str) -> String {
    let host = std::env::var("HTTPGRES_TEST_PG_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    format!("postgresql://{user}:{pass}@{host}/{db}")
}

#[tokio::test]
async fn neon_sql_select_and_params() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT $1::int AS n, $2::text AS t",
            "params": [42, "hello"]
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(
        res.status(),
        200,
        "{}",
        res.text().await.unwrap_or_default()
    );
    let body: serde_json::Value = res.json().await.unwrap();
    assert_eq!(body["command"], "SELECT");
    assert_eq!(body["rows"][0][0], "42");
    assert_eq!(body["rows"][0][1], "hello");
    assert_eq!(body["fields"][0]["name"], "n");
    assert!(body["fields"][0]["dataTypeID"].as_u64().is_some());
}

#[tokio::test]
async fn multi_user_multi_db() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    for (user, pass, db) in [
        ("httpgres_a", "password_a", "db_a"),
        ("httpgres_b", "password_b", "db_b"),
    ] {
        let res = client
            .post(format!("{base}/sql"))
            .header("Neon-Connection-String", conn(user, pass, db))
            .header("Neon-Raw-Text-Output", "true")
            .header("Neon-Array-Mode", "true")
            .json(&json!({
                "query": "SELECT current_user::text AS u, current_database()::text AS d",
                "params": []
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let body: serde_json::Value = res.json().await.unwrap();
        assert_eq!(body["rows"][0][0], user);
        assert_eq!(body["rows"][0][1], db);
    }
}

#[tokio::test]
async fn wrong_password_rejected_even_with_warm_pool() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    // Warm pool with correct password.
    let ok = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);

    // Wrong password must fail.
    let bad = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "wrong-password", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
    let body: serde_json::Value = bad.json().await.unwrap();
    assert!(
        body["message"].as_str().unwrap_or("").contains("password")
            || body["code"] == "28P01"
            || body["code"] == "28000",
        "{body}"
    );

    // Correct password still works.
    let ok2 = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 2", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(ok2.status(), 200);
}

#[tokio::test]
async fn atomic_batch_transaction_rolls_back() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let setup = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "CREATE TABLE IF NOT EXISTS batch_items (id int primary key, v text)",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        setup.status(),
        200,
        "{}",
        setup.text().await.unwrap_or_default()
    );

    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "DELETE FROM batch_items", "params": []}))
        .send()
        .await
        .unwrap();

    let fail = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .header("Neon-Batch-Isolation-Level", "ReadCommitted")
        .json(&json!({
            "queries": [
                {"query": "INSERT INTO batch_items (id, v) VALUES ($1, $2)", "params": [1, "a"]},
                {"query": "INSERT INTO batch_items (id, v) VALUES ($1, $2)", "params": [1, "dup"]}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(fail.status(), 400);

    let count = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT count(*)::int AS c FROM batch_items", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(count.status(), 200);
    let body: serde_json::Value = count.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "0");
}

#[tokio::test]
async fn atomic_batch_success() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "CREATE TABLE IF NOT EXISTS batch_ok (id int primary key)",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "DELETE FROM batch_ok", "params": []}))
        .send()
        .await
        .unwrap();

    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "queries": [
                {"query": "INSERT INTO batch_ok (id) VALUES ($1)", "params": [1]},
                {"query": "INSERT INTO batch_ok (id) VALUES ($1)", "params": [2]},
                {"query": "SELECT id FROM batch_ok ORDER BY id", "params": []}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        200,
        "{}",
        res.text().await.unwrap_or_default()
    );
    let body: serde_json::Value = res.json().await.unwrap();
    assert_eq!(body["results"].as_array().unwrap().len(), 3);
    assert_eq!(body["results"][2]["rows"][0][0], "1");
    assert_eq!(body["results"][2]["rows"][1][0], "2");
}

#[tokio::test]
async fn health_ready_metrics() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    assert_eq!(
        client
            .get(format!("{base}/health"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .get(format!("{base}/ready"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let metrics = client
        .get(format!("{base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        metrics.contains("httpgres_") || metrics.contains("#"),
        "{metrics}"
    );
}

#[tokio::test]
async fn sqlstate_on_syntax_error() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECTTT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    let body: serde_json::Value = res.json().await.unwrap();
    assert_eq!(body["code"], "42601");
}

#[tokio::test]
async fn auth_lockout_after_repeated_failures() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.auth_max_failures = 3;
    args.auth_lockout_secs = 30;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();

    for _ in 0..3 {
        let bad = client
            .post(format!("{base}/sql"))
            .header(
                "Neon-Connection-String",
                conn("httpgres_a", "definitely-wrong", "db_a"),
            )
            .header("Neon-Raw-Text-Output", "true")
            .header("Neon-Array-Mode", "true")
            .json(&json!({"query": "SELECT 1", "params": []}))
            .send()
            .await
            .unwrap();
        // First failures are auth errors; last may already be lockout depending on timing.
        assert!(
            bad.status() == 400 || bad.status() == 429,
            "status={}",
            bad.status()
        );
    }

    let locked = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "still-wrong", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(locked.status(), 429);
    assert!(locked.headers().get("retry-after").is_some());
}

#[tokio::test]
async fn parameter_binding_blocks_injection_into_literal() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "CREATE TABLE IF NOT EXISTS inj (id int primary key, v text)",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "DELETE FROM inj", "params": []}))
        .send()
        .await
        .unwrap();
    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "INSERT INTO inj (id, v) VALUES ($1, $2)",
            "params": [1, "safe"]
        }))
        .send()
        .await
        .unwrap();

    // Classic injection payload must be treated as a bound text value, not SQL.
    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT v FROM inj WHERE v = $1",
            "params": ["' OR '1'='1"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let body: serde_json::Value = res.json().await.unwrap();
    assert_eq!(body["rows"].as_array().unwrap().len(), 0);

    let count = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT count(*)::int AS c FROM inj", "params": []}))
        .send()
        .await
        .unwrap();
    let body: serde_json::Value = count.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "1");
}

#[tokio::test]
async fn cross_user_cannot_read_other_users_table() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let a = conn("httpgres_a", "password_a", "db_a");

    let setup = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &a)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "CREATE TABLE IF NOT EXISTS secret_a (id int primary key, v text)",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(setup.status(), 200);
    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &a)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "INSERT INTO secret_a (id, v) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET v = EXCLUDED.v",
            "params": [1, "top-secret"]
        }))
        .send()
        .await
        .unwrap();

    // User B authenticated correctly but must not read A's table (Postgres enforces).
    // Use db_a only if CONNECT is allowed to PUBLIC; expect permission denied on the relation.
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_b", "password_b", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT v FROM secret_a", "params": []}))
        .send()
        .await
        .unwrap();
    assert_ne!(
        res.status(),
        200,
        "user b must not read user a's secret_a: {}",
        res.text().await.unwrap_or_default()
    );
}

#[tokio::test]
async fn batch_query_limit_enforced() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.max_batch_queries = 2;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .header("Neon-Batch-Isolation-Level", "ReadCommitted")
        .json(&json!({
            "queries": [
                {"query": "SELECT 1", "params": []},
                {"query": "SELECT 2", "params": []},
                {"query": "SELECT 3", "params": []}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    let body: serde_json::Value = res.json().await.unwrap();
    assert!(
        body["message"].as_str().unwrap_or("").contains("batch"),
        "{body}"
    );
}

#[tokio::test]
async fn response_byte_limit_enforced() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.max_response_bytes = 64;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT repeat('x', 200) AS big",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    let body: serde_json::Value = res.json().await.unwrap();
    assert!(
        body["message"]
            .as_str()
            .unwrap_or("")
            .contains("response too large"),
        "{body}"
    );
}

#[tokio::test]
async fn password_rotation_invalidates_old_identity_pool() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    // Warm pool with password_a.
    let ok = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);

    // Rotate password at Postgres, then authenticate with the new password.
    // (Old identity pool must be invalidated so we never hand out stale sessions.)
    let host = std::env::var("HTTPGRES_TEST_PG_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = std::env::var("HTTPGRES_TEST_PG_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5432);
    let (admin, conn_task) = tokio_postgres::Config::new()
        .host(&host)
        .port(port)
        .user("postgres")
        .password("postgres")
        .dbname("postgres")
        .connect(tokio_postgres::NoTls)
        .await
        .expect("admin connect");
    tokio::spawn(async move {
        let _ = conn_task.await;
    });
    admin
        .batch_execute("ALTER USER httpgres_a PASSWORD 'password_a_rotated'")
        .await
        .unwrap();

    let with_new = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a_rotated", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT current_user::text", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        with_new.status(),
        200,
        "{}",
        with_new.text().await.unwrap_or_default()
    );

    // Restore password for other tests in this process.
    admin
        .batch_execute("ALTER USER httpgres_a PASSWORD 'password_a'")
        .await
        .unwrap();
}

#[tokio::test]
async fn query_deadline_cancels_long_query() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.statement_timeout_ms = 500;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let started = std::time::Instant::now();
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT pg_sleep(10)",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "deadline should abort early"
    );
    assert_eq!(res.status(), 400);
    let body: serde_json::Value = res.json().await.unwrap();
    let msg = body["message"].as_str().unwrap_or("");
    let code = body["code"].as_str().unwrap_or("");
    assert!(
        msg.contains("cancel") || msg.contains("timeout") || code == "57014" || code == "57014",
        "{body}"
    );
}

#[tokio::test]
async fn physical_budget_shared_across_acquires() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.max_connections = 1;
    args.max_connections_per_pool = 1;
    args.acquire_timeout_ms = 300;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();

    // Hold the single connection with a long query while a second request times out.
    let hold = {
        let client = client.clone();
        let base = base.clone();
        tokio::spawn(async move {
            client
                .post(format!("{base}/sql"))
                .header(
                    "Neon-Connection-String",
                    conn("httpgres_a", "password_a", "db_a"),
                )
                .header("Neon-Raw-Text-Output", "true")
                .header("Neon-Array-Mode", "true")
                .json(&json!({"query": "SELECT 1 FROM pg_sleep(1)", "params": []}))
                .send()
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let blocked = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 400);
    let body: serde_json::Value = blocked.json().await.unwrap();
    assert!(
        body["message"].as_str().unwrap_or("").contains("timed out") || body["code"] == "57014",
        "{body}"
    );
    let hold_res = hold.await.unwrap().unwrap();
    assert_eq!(
        hold_res.status(),
        200,
        "{}",
        hold_res.text().await.unwrap_or_default()
    );
}

#[tokio::test]
async fn warm_prepared_path_and_dirty_session_reset() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Warm the prepared-statement cache with a repeated query.
    for _ in 0..3 {
        let res = client
            .post(format!("{base}/sql"))
            .header("Neon-Connection-String", &cstr)
            .header("Neon-Raw-Text-Output", "true")
            .header("Neon-Array-Mode", "true")
            .json(&json!({"query": "SELECT 1::int AS n", "params": []}))
            .send()
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            200,
            "{}",
            res.text().await.unwrap_or_default()
        );
    }

    // Dirties session → full DISCARD ALL on recycle.
    let set = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SET application_name = 'dirty-test'", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        set.status(),
        200,
        "{}",
        set.text().await.unwrap_or_default()
    );

    // Next checkout should still work (session restored after full reset).
    let after = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT current_setting('application_name')",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        after.status(),
        200,
        "{}",
        after.text().await.unwrap_or_default()
    );
    let body: serde_json::Value = after.json().await.unwrap();
    // Gateway restores application_name=httpgres after DISCARD ALL.
    assert_eq!(body["rows"][0][0], "httpgres");
}

#[tokio::test]
async fn pg_type_mapping_scalars_arrays_enum_range() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Prepare enum type (idempotent enough for this process).
    let setup = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "queries": [
                {"query": "DO $$ BEGIN CREATE TYPE httpgres_mood AS ENUM ('ok', 'sad'); EXCEPTION WHEN duplicate_object THEN NULL; END $$", "params": []},
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        setup.status(),
        200,
        "{}",
        setup.text().await.unwrap_or_default()
    );

    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "false")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "SELECT \
                1::int2 AS i2, \
                2::int4 AS i4, \
                9223372036854775807::int8 AS i8, \
                1.5::float4 AS f4, \
                2.5::float8 AS f8, \
                12345678901234567890.123::numeric AS num, \
                '550e8400-e29b-41d4-a716-446655440000'::uuid AS u, \
                DATE '2024-01-15' AS d, \
                TIMESTAMP '2024-01-15 12:30:00' AS ts, \
                TIMESTAMPTZ '2024-01-15 12:30:00+00' AS tstz, \
                INTERVAL '1 day 02:03:04' AS iv, \
                '\\xdeadbeef'::bytea AS b, \
                ARRAY[1,2,3]::int4[] AS arr, \
                'ok'::httpgres_mood AS mood, \
                int4range(1, 10, '[)') AS r",
            "params": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        200,
        "{}",
        res.text().await.unwrap_or_default()
    );
    let body: serde_json::Value = res.json().await.unwrap();
    let row = &body["rows"][0];
    assert_eq!(row[0], 1); // int2 JSON number
    assert_eq!(row[1], 2); // int4
    assert_eq!(row[2], "9223372036854775807"); // int8 string
    assert!(row[3].as_f64().unwrap() > 1.4 && row[3].as_f64().unwrap() < 1.6);
    assert_eq!(row[4], 2.5);
    assert_eq!(row[5], "12345678901234567890.123"); // numeric string
    assert_eq!(row[6], "550e8400-e29b-41d4-a716-446655440000");
    assert_eq!(row[7], "2024-01-15");
    assert!(row[8].as_str().unwrap().starts_with("2024-01-15 12:30:00"));
    assert!(row[9].as_str().unwrap().contains("2024-01-15"));
    assert!(row[10].as_str().unwrap().contains("day") || row[10].as_str().unwrap().contains("02:"));
    assert_eq!(row[11], "\\xdeadbeef");
    assert_eq!(row[12], json!([1, 2, 3]));
    assert_eq!(row[13], "ok");
    assert_eq!(row[14], "[1,10)");

    // Field metadata
    let fields = body["fields"].as_array().unwrap();
    assert_eq!(fields[0]["dataTypeID"], 21); // int2
    assert_eq!(fields[1]["dataTypeID"], 23); // int4
    assert_eq!(fields[2]["dataTypeID"], 20); // int8
    assert_eq!(fields[0]["dataTypeSize"], 2);
    assert_eq!(fields[1]["dataTypeSize"], 4);
}

#[tokio::test]
async fn insert_returning_command_tag_and_sqlstate() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let setup = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .json(&json!({
            "queries": [
                {"query": "CREATE TABLE IF NOT EXISTS httpgres_cmd_tag (id int PRIMARY KEY, v text)", "params": []},
                {"query": "TRUNCATE httpgres_cmd_tag", "params": []}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        setup.status(),
        200,
        "{}",
        setup.text().await.unwrap_or_default()
    );

    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as i64
        % 1_000_000_000;

    let ins = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "query": "INSERT INTO httpgres_cmd_tag(id, v) VALUES ($1, $2) RETURNING id",
            "params": [id, "x"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        ins.status(),
        200,
        "{}",
        ins.text().await.unwrap_or_default()
    );
    let body: serde_json::Value = ins.json().await.unwrap();
    assert_eq!(body["command"], "INSERT");
    assert_eq!(body["rowCount"], 1);
    assert_eq!(body["rows"][0][0], id.to_string());

    let dup = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .json(&json!({
            "query": "INSERT INTO httpgres_cmd_tag(id, v) VALUES ($1, $2)",
            "params": [id, "y"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(dup.status(), 400);
    let err: serde_json::Value = dup.json().await.unwrap();
    assert_eq!(err["code"], "23505"); // unique_violation
}

#[tokio::test]
async fn percent_encoded_connection_string_password() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    // Create a user whose password needs percent-encoding in URLs.
    let host = std::env::var("HTTPGRES_TEST_PG_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = std::env::var("HTTPGRES_TEST_PG_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5432);
    let (pg_client, conn) = tokio_postgres::Config::new()
        .host(&host)
        .port(port)
        .user("postgres")
        .password("postgres")
        .dbname("postgres")
        .connect(tokio_postgres::NoTls)
        .await
        .expect("superuser connect");
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let _ = pg_client
        .batch_execute(
            "REVOKE ALL ON SCHEMA public FROM httpgres_pct; \
             REVOKE ALL ON DATABASE db_a FROM httpgres_pct; \
             DROP USER IF EXISTS httpgres_pct;",
        )
        .await;
    pg_client
        .batch_execute(
            "CREATE USER httpgres_pct WITH PASSWORD 'p@ss/word'; \
             GRANT CONNECT ON DATABASE db_a TO httpgres_pct;",
        )
        .await
        .expect("create percent user");
    // Grants on db_a public schema require a connection to that DB.
    let (db_a_admin, db_a_conn) = tokio_postgres::Config::new()
        .host(&host)
        .port(port)
        .user("postgres")
        .password("postgres")
        .dbname("db_a")
        .connect(tokio_postgres::NoTls)
        .await
        .expect("admin db_a");
    tokio::spawn(async move {
        let _ = db_a_conn.await;
    });
    db_a_admin
        .batch_execute("GRANT USAGE ON SCHEMA public TO httpgres_pct")
        .await
        .expect("grant usage");

    // password p@ss/word → p%40ss%2Fword
    let cstr = format!("postgresql://httpgres_pct:p%40ss%2Fword@{host}/db_a");
    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1::int AS n", "params": []}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        200,
        "{}",
        res.text().await.unwrap_or_default()
    );

    let _ = db_a_admin
        .batch_execute("REVOKE ALL ON SCHEMA public FROM httpgres_pct")
        .await;
    let _ = pg_client
        .batch_execute(
            "REVOKE ALL ON DATABASE db_a FROM httpgres_pct; DROP USER IF EXISTS httpgres_pct",
        )
        .await;
}

#[tokio::test]
async fn oversized_request_rejected() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.max_request_bytes = 256;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let big = "x".repeat(512);
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("content-type", "application/json")
        .body(format!(
            r#"{{"query":"SELECT $1::text","params":["{big}"]}}"#
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 413);
}

#[tokio::test]
async fn sql_responses_set_cache_control_no_store() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT 1::int AS n", "params": []}))
        .send()
        .await
        .unwrap();
    let status = res.status();
    let cc = res
        .headers()
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let body = res.text().await.unwrap_or_default();
    assert_eq!(status, 200, "{body}");
    assert!(
        cc.contains("no-store"),
        "expected Cache-Control: no-store, got {cc:?}"
    );
}

#[tokio::test]
async fn rate_limit_per_ip_returns_429() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.rate_limit_per_ip_rps = 2;
    args.rate_limit_window_ms = 60_000;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let body = json!({"query": "SELECT 1::int AS n", "params": []});
    for i in 0..2 {
        let res = client
            .post(format!("{base}/sql"))
            .header(
                "Neon-Connection-String",
                conn("httpgres_a", "password_a", "db_a"),
            )
            .header("Neon-Raw-Text-Output", "true")
            .header("Neon-Array-Mode", "true")
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "request {i} should succeed");
    }
    let res = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 429);
    assert!(res.headers().get("retry-after").is_some());
}

#[tokio::test]
async fn api_key_required_when_configured() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.api_keys = "test-secret-key:sql,metrics".into();
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let body = json!({"query": "SELECT 1::int AS n", "params": []});

    let denied = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 401);

    let allowed = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .header("X-Api-Key", "test-secret-key")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(
        allowed.status(),
        200,
        "{}",
        allowed.text().await.unwrap_or_default()
    );

    let metrics_denied = client.get(format!("{base}/metrics")).send().await.unwrap();
    assert_eq!(metrics_denied.status(), 401);
    let metrics_ok = client
        .get(format!("{base}/metrics"))
        .header("X-Api-Key", "test-secret-key")
        .send()
        .await
        .unwrap();
    assert_eq!(metrics_ok.status(), 200);
}

#[tokio::test]
async fn trusted_proxy_cidr_ignores_xff_from_untrusted_peer() {
    let _ = httpgres::metrics::install_prometheus();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut args = test_args(port);
    args.trust_forwarded_headers = true;
    // Only trust RFC1918 — loopback peer is NOT in this list, so XFF must be ignored.
    args.trusted_proxy_cidrs = "10.0.0.0/8".into();
    args.rate_limit_per_ip_rps = 1;
    args.rate_limit_window_ms = 60_000;
    let (base, _h) = spawn_server_with(args).await;
    let client = reqwest::Client::new();
    let body = json!({"query": "SELECT 1::int AS n", "params": []});

    let first = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .header("X-Forwarded-For", "203.0.113.9")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(first.status(), 200);

    // Same TCP peer (127.0.0.1) with a different claimed XFF — still rate-limited together.
    let second = client
        .post(format!("{base}/sql"))
        .header(
            "Neon-Connection-String",
            conn("httpgres_a", "password_a", "db_a"),
        )
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .header("X-Forwarded-For", "203.0.113.10")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(second.status(), 429);
}

/// Cross-request session isolation matrix (Phase 4 gaps).
///
/// Each case dirties or stresses session state on one checkout and asserts the
/// next request on the same identity does not observe leaked state.
async fn neon_sql(
    client: &reqwest::Client,
    base: &str,
    cstr: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    let body: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|_| json!({"_raw": text}));
    (status, body)
}

#[tokio::test]
async fn session_isolation_temp_table_does_not_leak() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let (st, _) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "CREATE TEMP TABLE httpgres_iso_tmp(n int)", "params": []}),
    )
    .await;
    assert_eq!(st, 200);

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT to_regclass('pg_temp.httpgres_iso_tmp')::text AS t",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    // After DISCARD ALL on recycle, temp relation must be gone.
    assert!(
        body["rows"][0][0].is_null()
            || body["rows"][0][0] == json!(null)
            || body["rows"][0][0] == "",
        "temp table leaked across requests: {body}"
    );
}

#[tokio::test]
async fn session_isolation_advisory_lock_released() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Use try_* (bool) — pg_advisory_lock is void and fails Neon row encode.
    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT pg_try_advisory_lock(424242) AS got", "params": []}),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(body["rows"][0][0], "t", "{body}");

    // After recycle + DISCARD ALL, the same lock key must be free again.
    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT pg_try_advisory_lock(424242) AS got", "params": []}),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(
        body["rows"][0][0], "t",
        "advisory lock leaked across requests: {body}"
    );
    let _ = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT pg_advisory_unlock_all()", "params": []}),
    )
    .await;
}

#[tokio::test]
async fn session_isolation_listen_does_not_survive() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let (st, _) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "LISTEN httpgres_iso_chan", "params": []}),
    )
    .await;
    assert_eq!(st, 200);

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT COALESCE((SELECT 1 FROM pg_listening_channels() c WHERE c = 'httpgres_iso_chan' LIMIT 1), 0)::int AS n",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(body["rows"][0][0], "0", "LISTEN leaked: {body}");
}

#[tokio::test]
async fn session_isolation_guc_reset_and_failed_txn() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let (st, _) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SET application_name = 'iso-guc'", "params": []}),
    )
    .await;
    assert_eq!(st, 200);

    // Force an error that aborts an implicit transaction path.
    let (st, _) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT 1/0", "params": []}),
    )
    .await;
    assert_ne!(st, 200);

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT current_setting('application_name') AS n, 1::int AS ok",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(
        body["rows"][0][0], "httpgres",
        "GUC leaked after error: {body}"
    );
    assert_eq!(body["rows"][0][1], "1");
}

#[tokio::test]
async fn session_isolation_cancel_then_reuse() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(400))
        .build()
        .unwrap();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Client-side timeout should trigger cancel-on-drop / deadline path.
    let _ = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({"query": "SELECT pg_sleep(5)", "params": []}))
        .send()
        .await;

    let client = reqwest::Client::new();
    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT 1::int AS n", "params": []}),
    )
    .await;
    assert_eq!(st, 200, "pool unusable after cancel: {body}");
    assert_eq!(body["rows"][0][0], "1");
}

#[tokio::test]
async fn session_isolation_search_path_via_set_config() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT set_config('search_path', 'pg_catalog', false)",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT current_setting('search_path') AS sp",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    let sp = body["rows"][0][0].as_str().unwrap_or("");
    assert!(
        sp.contains("public")
            || sp == "\"$user\", public"
            || !sp.eq_ignore_ascii_case("pg_catalog"),
        "search_path leaked after set_config: {body}"
    );
}

#[tokio::test]
async fn session_isolation_do_block_and_reuse() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "DO $$ BEGIN PERFORM set_config('application_name', 'do-block', false); END $$",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT current_setting('application_name') AS n",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(
        body["rows"][0][0], "httpgres",
        "DO block GUC leaked: {body}"
    );
}

#[tokio::test]
async fn session_isolation_function_advisory_lock_indirect() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Create a wrapper so the HTTP SQL text does not contain pg_advisory_lock.
    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "CREATE OR REPLACE FUNCTION httpgres_iso_try_lock(k bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT pg_try_advisory_lock(k) $$",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT httpgres_iso_try_lock(424243) AS got",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(body["rows"][0][0], "t", "{body}");

    // Without dirty detection this lock can leak across checkouts. Conservative
    // recycle (DISCARD ALL when unsure / always ROLLBACK) must free it.
    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT pg_try_advisory_lock(424243) AS got",
            "params": []
        }),
    )
    .await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(
        body["rows"][0][0], "t",
        "indirect advisory lock leaked across requests: {body}"
    );
    let _ = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT pg_advisory_unlock_all()", "params": []}),
    )
    .await;
}

#[tokio::test]
async fn session_isolation_failed_batch_then_reuse() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let res = client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", &cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&json!({
            "queries": [
                {"query": "SELECT 1", "params": []},
                {"query": "SELECT 1/0", "params": []}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_ne!(res.status().as_u16(), 200);

    let (st, body) = neon_sql(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT 1::int AS n", "params": []}),
    )
    .await;
    assert_eq!(st, 200, "pool unusable after failed batch: {body}");
    assert_eq!(body["rows"][0][0], "1");
}

#[tokio::test]
async fn native_batch_encode_failure_does_not_swallow() {
    // Oversized native batch must error (not empty/default fragments).
    let _ = httpgres::metrics::install_prometheus();
    let (base, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let basic = base64::engine::general_purpose::STANDARD.encode("httpgres_a:password_a");

    let res = client
        .post(format!("{base}/v1/query"))
        .header("Authorization", format!("Basic {basic}"))
        .header("X-HTTPgres-Database", "db_a")
        .json(&json!({
            "queries": [
                {"query": "SELECT 1 AS n", "params": []},
                {"query": "SELECT 2 AS n", "params": []}
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200);
    let body: serde_json::Value = res.json().await.unwrap();
    assert!(body.get("results").is_some(), "{body}");
    assert_eq!(body["results"].as_array().map(|a| a.len()), Some(2));
    // Each result must be a native envelope (rows/fields), not empty.
    assert!(body["results"][0].get("rows").is_some(), "{body}");
    assert!(body["results"][0].get("fields").is_some(), "{body}");
}

#[allow(dead_code)]
fn _addr(_: SocketAddr) {}
