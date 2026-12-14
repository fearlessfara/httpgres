//! App-emulation integration scenarios against real PostgreSQL (§18).
//!
//! Covers migrate→seed→query, multi-step transactions (commit / rollback /
//! savepoints / disconnect rollback), HTTP CRUD, and auth isolation with a
//! warm pool.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use httpgres::config::Args;
use httpgres::state::AppState;
use serde_json::json;
use tokio::net::TcpListener;
use tokio_postgres::NoTls;

fn test_args() -> Args {
    Args {
        listen_addr: "127.0.0.1:0".into(),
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
        max_ws_sessions: 16,
        ws_idle_timeout_ms: 30_000,
        ws_max_message_bytes: 1_048_576,
        log_format: "text".into(),
        tls_cert: None,
        tls_key: None,
        trusted_local: true,
        tls_terminated_externally: false,
        trust_forwarded_headers: false,
        auth_max_failures: 50,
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

async fn spawn_server() -> (String, u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().unwrap();
    let mut args = test_args();
    args.listen_addr = addr.to_string();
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
    (format!("http://{addr}"), addr.port(), handle)
}

async fn spawn_bridge(gateway_port: u16) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let endpoint = format!("ws://127.0.0.1:{gateway_port}/v2");
    let bridge = httpgres_bridge::Bridge::new(httpgres_bridge::BridgeConfig {
        listen_addr: addr,
        endpoint,
        max_sessions: 8,
        idle_timeout: Duration::from_secs(30),
        connect_timeout: Duration::from_secs(5),
    })
    .unwrap();
    tokio::spawn(async move {
        let _ = bridge.run_on(listener).await;
    });
    tokio::time::sleep(Duration::from_millis(40)).await;
    addr
}

async fn pg_connect(
    bridge: std::net::SocketAddr,
    user: &str,
    pass: &str,
    db: &str,
) -> tokio_postgres::Client {
    let conn_str = format!(
        "host={} port={} user={} password={} dbname={}",
        bridge.ip(),
        bridge.port(),
        user,
        pass,
        db
    );
    let (client, connection) = tokio_postgres::connect(&conn_str, NoTls).await.unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

fn conn(user: &str, pass: &str, db: &str) -> String {
    let host = std::env::var("HTTPGRES_TEST_PG_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    format!("postgresql://{user}:{pass}@{host}/{db}")
}

async fn sql_post(
    client: &reqwest::Client,
    base: &str,
    cstr: &str,
    body: serde_json::Value,
) -> reqwest::Response {
    client
        .post(format!("{base}/sql"))
        .header("Neon-Connection-String", cstr)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn migrate_seed_query_over_http() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _port, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    // Migrate (app schema).
    for ddl in [
        "DROP TABLE IF EXISTS app_emul_orders",
        "DROP TABLE IF EXISTS app_emul_products",
        "CREATE TABLE app_emul_products (
            id serial PRIMARY KEY,
            sku text NOT NULL UNIQUE,
            name text NOT NULL,
            price_cents int NOT NULL
         )",
        "CREATE TABLE app_emul_orders (
            id serial PRIMARY KEY,
            product_id int NOT NULL REFERENCES app_emul_products(id),
            qty int NOT NULL,
            created_at timestamptz NOT NULL DEFAULT now()
         )",
    ] {
        let res = sql_post(&client, &base, &cstr, json!({"query": ddl, "params": []})).await;
        assert_eq!(
            res.status(),
            200,
            "migrate step failed: {}",
            res.text().await.unwrap_or_default()
        );
    }

    // Seed.
    let seed = sql_post(
        &client,
        &base,
        &cstr,
        json!({
            "queries": [
                {"query": "INSERT INTO app_emul_products (sku, name, price_cents) VALUES ($1, $2, $3)", "params": ["SKU-1", "Widget", 999]},
                {"query": "INSERT INTO app_emul_products (sku, name, price_cents) VALUES ($1, $2, $3)", "params": ["SKU-2", "Gadget", 1499]}
            ]
        }),
    )
    .await;
    assert_eq!(
        seed.status(),
        200,
        "{}",
        seed.text().await.unwrap_or_default()
    );

    // Query.
    let listed = sql_post(
        &client,
        &base,
        &cstr,
        json!({
            "query": "SELECT sku, name, price_cents FROM app_emul_products ORDER BY sku",
            "params": []
        }),
    )
    .await;
    assert_eq!(listed.status(), 200);
    let body: serde_json::Value = listed.json().await.unwrap();
    assert_eq!(body["rows"].as_array().unwrap().len(), 2);
    assert_eq!(body["rows"][0][0], "SKU-1");
    assert_eq!(body["rows"][1][1], "Gadget");
}

#[tokio::test]
async fn http_crud_lifecycle() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _port, _h) = spawn_server().await;
    let client = reqwest::Client::new();
    let cstr = conn("httpgres_a", "password_a", "db_a");

    let _ = sql_post(
        &client,
        &base,
        &cstr,
        json!({
            "query": "CREATE TABLE IF NOT EXISTS app_emul_crud (id int primary key, v text)",
            "params": []
        }),
    )
    .await;
    let _ = sql_post(
        &client,
        &base,
        &cstr,
        json!({"query": "DELETE FROM app_emul_crud", "params": []}),
    )
    .await;

    let insert = sql_post(
        &client,
        &base,
        &cstr,
        json!({
            "query": "INSERT INTO app_emul_crud (id, v) VALUES ($1, $2) RETURNING id, v",
            "params": [1, "create"]
        }),
    )
    .await;
    assert_eq!(insert.status(), 200);
    let body: serde_json::Value = insert.json().await.unwrap();
    assert_eq!(body["rows"][0][1], "create");

    let update = sql_post(
        &client,
        &base,
        &cstr,
        json!({
            "query": "UPDATE app_emul_crud SET v = $1 WHERE id = $2 RETURNING v",
            "params": ["update", 1]
        }),
    )
    .await;
    assert_eq!(update.status(), 200);
    let body: serde_json::Value = update.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "update");

    let read = sql_post(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT v FROM app_emul_crud WHERE id = $1", "params": [1]}),
    )
    .await;
    let body: serde_json::Value = read.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "update");

    let delete = sql_post(
        &client,
        &base,
        &cstr,
        json!({"query": "DELETE FROM app_emul_crud WHERE id = $1", "params": [1]}),
    )
    .await;
    assert_eq!(delete.status(), 200);
    let count = sql_post(
        &client,
        &base,
        &cstr,
        json!({"query": "SELECT count(*)::int FROM app_emul_crud", "params": []}),
    )
    .await;
    let body: serde_json::Value = count.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "0");
}

#[tokio::test]
async fn auth_isolation_and_warm_pool_wrong_password() {
    let _ = httpgres::metrics::install_prometheus();
    let (base, _port, _h) = spawn_server().await;
    let client = reqwest::Client::new();

    // Warm pool as user A.
    let ok = sql_post(
        &client,
        &base,
        &conn("httpgres_a", "password_a", "db_a"),
        json!({"query": "SELECT current_user::text", "params": []}),
    )
    .await;
    assert_eq!(ok.status(), 200);
    let body: serde_json::Value = ok.json().await.unwrap();
    assert_eq!(body["rows"][0][0], "httpgres_a");

    // Wrong password must not reuse warm pool.
    let bad = sql_post(
        &client,
        &base,
        &conn("httpgres_a", "wrong-password", "db_a"),
        json!({"query": "SELECT 1", "params": []}),
    )
    .await;
    assert_eq!(bad.status(), 400);
    let body: serde_json::Value = bad.json().await.unwrap();
    assert!(
        body["message"].as_str().unwrap_or("").contains("password")
            || body["code"] == "28P01"
            || body["code"] == "28000",
        "{body}"
    );

    // User B is isolated — cannot see A's secret table.
    let _ = sql_post(
        &client,
        &base,
        &conn("httpgres_a", "password_a", "db_a"),
        json!({
            "query": "CREATE TABLE IF NOT EXISTS app_emul_secret (id int primary key, v text)",
            "params": []
        }),
    )
    .await;
    let _ = sql_post(
        &client,
        &base,
        &conn("httpgres_a", "password_a", "db_a"),
        json!({
            "query": "INSERT INTO app_emul_secret (id, v) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET v = EXCLUDED.v",
            "params": [1, "classified"]
        }),
    )
    .await;

    let cross = sql_post(
        &client,
        &base,
        &conn("httpgres_b", "password_b", "db_a"),
        json!({"query": "SELECT v FROM app_emul_secret", "params": []}),
    )
    .await;
    assert_ne!(
        cross.status(),
        200,
        "user B must not read A's table: {}",
        cross.text().await.unwrap_or_default()
    );

    // Correct password still works after failures.
    let ok2 = sql_post(
        &client,
        &base,
        &conn("httpgres_a", "password_a", "db_a"),
        json!({"query": "SELECT 2", "params": []}),
    )
    .await;
    assert_eq!(ok2.status(), 200);
}

#[tokio::test]
async fn ws_bridge_commit_rollback_savepoint() {
    let _ = httpgres::metrics::install_prometheus();
    let (_base, port, _h) = spawn_server().await;
    let bridge = spawn_bridge(port).await;
    let client = pg_connect(bridge, "httpgres_a", "password_a", "db_a").await;

    client
        .batch_execute(
            "DROP TABLE IF EXISTS app_emul_ws_tx;
             CREATE TABLE app_emul_ws_tx (id int primary key, v text)",
        )
        .await
        .unwrap();

    // Commit path.
    client.batch_execute("BEGIN").await.unwrap();
    client
        .execute(
            "INSERT INTO app_emul_ws_tx (id, v) VALUES ($1, $2)",
            &[&1_i32, &"committed"],
        )
        .await
        .unwrap();
    client.batch_execute("COMMIT").await.unwrap();

    let row = client
        .query_one("SELECT v FROM app_emul_ws_tx WHERE id = $1", &[&1_i32])
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "committed");

    // Rollback path.
    client.batch_execute("BEGIN").await.unwrap();
    client
        .execute(
            "INSERT INTO app_emul_ws_tx (id, v) VALUES ($1, $2)",
            &[&2_i32, &"rolled"],
        )
        .await
        .unwrap();
    client.batch_execute("ROLLBACK").await.unwrap();
    let count: i64 = client
        .query_one(
            "SELECT count(*) FROM app_emul_ws_tx WHERE id = $1",
            &[&2_i32],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 0);

    // Savepoint path.
    client.batch_execute("BEGIN").await.unwrap();
    client
        .execute(
            "INSERT INTO app_emul_ws_tx (id, v) VALUES ($1, $2)",
            &[&3_i32, &"keep"],
        )
        .await
        .unwrap();
    client.batch_execute("SAVEPOINT s1").await.unwrap();
    client
        .execute(
            "INSERT INTO app_emul_ws_tx (id, v) VALUES ($1, $2)",
            &[&4_i32, &"discard"],
        )
        .await
        .unwrap();
    client
        .batch_execute("ROLLBACK TO SAVEPOINT s1")
        .await
        .unwrap();
    client.batch_execute("COMMIT").await.unwrap();

    let kept: i64 = client
        .query_one(
            "SELECT count(*) FROM app_emul_ws_tx WHERE id IN (3, 4)",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(kept, 1);
    let v: String = client
        .query_one("SELECT v FROM app_emul_ws_tx WHERE id = 3", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(v, "keep");
}

#[tokio::test]
async fn ws_bridge_disconnect_rolls_back_open_transaction() {
    let _ = httpgres::metrics::install_prometheus();
    let (_base, port, _h) = spawn_server().await;
    let bridge = spawn_bridge(port).await;

    // Prepare table via a short-lived connection.
    {
        let setup = pg_connect(bridge, "httpgres_a", "password_a", "db_a").await;
        setup
            .batch_execute(
                "DROP TABLE IF EXISTS app_emul_ws_disc;
                 CREATE TABLE app_emul_ws_disc (id int primary key)",
            )
            .await
            .unwrap();
    }

    // Open a transaction, insert, then drop the client without COMMIT.
    {
        let client = pg_connect(bridge, "httpgres_a", "password_a", "db_a").await;
        client.batch_execute("BEGIN").await.unwrap();
        client
            .execute("INSERT INTO app_emul_ws_disc (id) VALUES ($1)", &[&99_i32])
            .await
            .unwrap();
        // Drop client → TCP close → Postgres aborts the open transaction.
        drop(client);
    }

    tokio::time::sleep(Duration::from_millis(200)).await;

    let verify = pg_connect(bridge, "httpgres_a", "password_a", "db_a").await;
    let count: i64 = verify
        .query_one("SELECT count(*) FROM app_emul_ws_disc", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        count, 0,
        "uncommitted insert must roll back after client disconnect"
    );
}

#[tokio::test]
async fn ws_bridge_crud() {
    let _ = httpgres::metrics::install_prometheus();
    let (_base, port, _h) = spawn_server().await;
    let bridge = spawn_bridge(port).await;
    let client = pg_connect(bridge, "httpgres_a", "password_a", "db_a").await;

    client
        .batch_execute(
            "DROP TABLE IF EXISTS app_emul_ws_crud;
             CREATE TABLE app_emul_ws_crud (id int primary key, v text)",
        )
        .await
        .unwrap();

    client
        .execute(
            "INSERT INTO app_emul_ws_crud (id, v) VALUES ($1, $2)",
            &[&1_i32, &"a"],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE app_emul_ws_crud SET v = $1 WHERE id = $2",
            &[&"b", &1_i32],
        )
        .await
        .unwrap();
    let row = client
        .query_one("SELECT v FROM app_emul_ws_crud WHERE id = $1", &[&1_i32])
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "b");
    client
        .execute("DELETE FROM app_emul_ws_crud WHERE id = $1", &[&1_i32])
        .await
        .unwrap();
    let count: i64 = client
        .query_one("SELECT count(*) FROM app_emul_ws_crud", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(count, 0);
}
