//! Integration tests against a real PostgreSQL instance.
//!
//! Requires Postgres reachable at `HTTPGRES_TEST_PG_HOST` (default 127.0.0.1:5432)
//! with users/databases created by the test harness (or CI setup script).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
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
        statement_timeout_ms: 10_000,
        acquire_timeout_ms: 5_000,
        connect_timeout_ms: 5_000,
        max_request_bytes: 1_048_576,
        max_response_bytes: 1_048_576,
        max_ws_sessions: 32,
        ws_idle_timeout_ms: 60_000,
        ws_max_message_bytes: 1_048_576,
        log_format: "text".into(),
    }
}

async fn spawn_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().unwrap();
    let args = test_args(addr.port());
    let state = Arc::new(AppState::from_args(&args));
    let app: Router = httpgres::app::router(state);
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    // tiny wait for accept loop
    tokio::time::sleep(Duration::from_millis(50)).await;
    (format!("http://{addr}"), handle)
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

#[allow(dead_code)]
fn _addr(_: SocketAddr) {}
