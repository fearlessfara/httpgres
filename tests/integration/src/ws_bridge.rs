//! WebSocket wire + local TCP bridge integration tests against real Postgres.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use httpgres::config::Args;
use httpgres::state::AppState;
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
        max_ws_sessions: 4,
        ws_idle_timeout_ms: 5_000,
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

async fn spawn_server_with(args: Args) -> (u16, tokio::task::JoinHandle<()>, Arc<AppState>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().unwrap();
    let mut args = args;
    args.listen_addr = addr.to_string();
    let state = Arc::new(AppState::from_args(&args));
    let app_state = Arc::clone(&state);
    let app: Router = httpgres::app::router(state);
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    (addr.port(), handle, app_state)
}

async fn spawn_server() -> (u16, tokio::task::JoinHandle<()>, Arc<AppState>) {
    spawn_server_with(test_args()).await
}

async fn spawn_bridge(gateway_port: u16, path_and_query: &str) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let endpoint = format!("ws://127.0.0.1:{gateway_port}{path_and_query}");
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

async fn pg_connect(bridge: std::net::SocketAddr) -> tokio_postgres::Client {
    let conn_str = format!(
        "host={} port={} user=httpgres_a password=password_a dbname=db_a",
        bridge.ip(),
        bridge.port()
    );
    let (client, connection) = tokio_postgres::connect(&conn_str, NoTls).await.unwrap();
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

#[tokio::test]
async fn websocket_wire_interactive_transaction() {
    let _ = httpgres::metrics::install_prometheus();
    let (port, _h, _state) = spawn_server().await;
    let bridge = spawn_bridge(port, "/v2").await;
    let client = pg_connect(bridge).await;

    client.batch_execute("BEGIN").await.unwrap();
    client
        .batch_execute("CREATE TEMP TABLE ws_tx(id int primary key)")
        .await
        .unwrap();
    client
        .execute("INSERT INTO ws_tx(id) VALUES ($1)", &[&1_i32])
        .await
        .unwrap();
    let row = client
        .query_one("SELECT id FROM ws_tx WHERE id = $1", &[&1_i32])
        .await
        .unwrap();
    assert_eq!(row.get::<_, i32>(0), 1);
    client.batch_execute("COMMIT").await.unwrap();
}

#[tokio::test]
async fn websocket_neon_address_param_ignored_still_works() {
    let _ = httpgres::metrics::install_prometheus();
    let (port, _h, _state) = spawn_server().await;
    // Neon string-form wsProxy appends ?address=host:port — must not SSRF.
    let bridge = spawn_bridge(port, "/v2?address=evil.example:5432").await;
    let client = pg_connect(bridge).await;
    let row = client.query_one("SELECT 1::int AS n", &[]).await.unwrap();
    assert_eq!(row.get::<_, i32>(0), 1);
}

#[tokio::test]
async fn websocket_session_state_isolation() {
    let _ = httpgres::metrics::install_prometheus();
    let (port, _h, _state) = spawn_server().await;

    let a = pg_connect(spawn_bridge(port, "/v2").await).await;
    let b = pg_connect(spawn_bridge(port, "/v2").await).await;

    a.batch_execute("CREATE TEMP TABLE iso_a(x int)")
        .await
        .unwrap();
    a.execute("INSERT INTO iso_a(x) VALUES (1)", &[])
        .await
        .unwrap();

    let err = b
        .batch_execute("SELECT * FROM iso_a")
        .await
        .expect_err("temp table must not leak across WS sessions");
    let code = err
        .as_db_error()
        .map(|d| d.code().code().to_string())
        .or_else(|| err.code().map(|c| c.code().to_string()));
    assert_eq!(
        code.as_deref(),
        Some("42P01"),
        "expected undefined_table, got {err:?}"
    );
}

#[tokio::test]
async fn websocket_session_limit_enforced() {
    let _ = httpgres::metrics::install_prometheus();
    let mut args = test_args();
    args.max_ws_sessions = 1;
    let (port, _h, state) = spawn_server_with(args).await;

    let client = pg_connect(spawn_bridge(port, "/v2").await).await;
    client.query_one("SELECT 1", &[]).await.unwrap();
    assert_eq!(state.ws.active(), 1);

    let bridge2 = spawn_bridge(port, "/v2").await;
    let conn_str2 = format!(
        "host={} port={} user=httpgres_a password=password_a dbname=db_a",
        bridge2.ip(),
        bridge2.port()
    );
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        tokio_postgres::connect(&conn_str2, NoTls),
    )
    .await;
    assert!(
        matches!(result, Err(_) | Ok(Err(_))),
        "second WS session should be rejected when at limit"
    );
}

#[tokio::test]
async fn websocket_origin_allowlist_rejects() {
    let _ = httpgres::metrics::install_prometheus();
    let mut args = test_args();
    args.ws_allowed_origins = "https://app.example".into();
    let (port, _h, _state) = spawn_server_with(args).await;

    let url = format!("ws://127.0.0.1:{port}/v2");
    let req = tokio_tungstenite::tungstenite::http::Request::builder()
        .uri(&url)
        .header("Host", format!("127.0.0.1:{port}"))
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .header("Origin", "https://evil.example")
        .body(())
        .unwrap();
    let err = tokio_tungstenite::connect_async(req)
        .await
        .expect_err("evil origin must be rejected");
    let msg = format!("{err:?}");
    assert!(
        msg.contains("403") || msg.contains("Forbidden") || msg.contains("HTTP"),
        "unexpected error: {msg}"
    );
}

#[tokio::test]
async fn websocket_prepared_statement_and_savepoint() {
    let _ = httpgres::metrics::install_prometheus();
    let (port, _h, _state) = spawn_server().await;
    let client = pg_connect(spawn_bridge(port, "/ws").await).await;

    client.batch_execute("BEGIN").await.unwrap();
    client
        .batch_execute("CREATE TEMP TABLE sp(id int primary key)")
        .await
        .unwrap();
    client
        .batch_execute(
            "INSERT INTO sp(id) VALUES (1); SAVEPOINT s1; INSERT INTO sp(id) VALUES (2); ROLLBACK TO SAVEPOINT s1",
        )
        .await
        .unwrap();
    let stmt = client
        .prepare("SELECT count(*)::int FROM sp")
        .await
        .unwrap();
    let row = client.query_one(&stmt, &[]).await.unwrap();
    assert_eq!(row.get::<_, i32>(0), 1);
    client.batch_execute("COMMIT").await.unwrap();
}
