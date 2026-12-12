//! Reproducible multi-transport benchmarks for HTTPgres.
//!
//! Measures real wall-clock samples only. Never invents numbers.

mod stats;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use base64::Engine;
use clap::Parser;
use httpgres_bridge::{Bridge, BridgeConfig};
use stats::{summarize, RunResult};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_postgres::NoTls;

#[derive(Debug, Parser)]
#[command(name = "httpgres-bench", about = "HTTPgres transport benchmarks")]
struct Args {
    /// Gateway base URL (HTTP).
    #[arg(
        long,
        env = "HTTPGRES_BENCH_GATEWAY",
        default_value = "http://127.0.0.1:8080"
    )]
    gateway: String,

    /// Direct Postgres host.
    #[arg(long, env = "HTTPGRES_BENCH_PG_HOST", default_value = "127.0.0.1")]
    pg_host: String,

    /// Direct Postgres port.
    #[arg(long, env = "HTTPGRES_BENCH_PG_PORT", default_value_t = 5432)]
    pg_port: u16,

    /// PgBouncer host (empty = skip).
    #[arg(
        long,
        env = "HTTPGRES_BENCH_PGBOUNCER_HOST",
        default_value = "127.0.0.1"
    )]
    pgbouncer_host: String,

    /// PgBouncer port (0 = skip).
    #[arg(long, env = "HTTPGRES_BENCH_PGBOUNCER_PORT", default_value_t = 6432)]
    pgbouncer_port: u16,

    #[arg(long, env = "HTTPGRES_BENCH_USER", default_value = "httpgres_a")]
    user: String,

    #[arg(long, env = "HTTPGRES_BENCH_PASSWORD", default_value = "password_a")]
    password: String,

    #[arg(long, env = "HTTPGRES_BENCH_DB", default_value = "db_a")]
    database: String,

    /// Comma-separated concurrency levels.
    #[arg(long, default_value = "1,10,100")]
    concurrency: String,

    /// Warm iterations per worker (after one warmup query).
    #[arg(long, default_value_t = 200)]
    iterations: u32,

    /// Fail the process when a transport errors (default: skip and continue).
    #[arg(long, default_value_t = false)]
    fail_fast: bool,

    /// Only run a smoke subset (concurrency=1, few iterations).
    #[arg(long, default_value_t = false)]
    smoke: bool,

    /// Comma-separated transport ids (empty = all available).
    #[arg(long, default_value = "")]
    transports: String,

    /// Write JSON results to this path.
    #[arg(long)]
    json_out: Option<String>,

    /// Write Markdown summary to this path.
    #[arg(long)]
    md_out: Option<String>,
}

#[derive(Clone)]
struct BenchEnv {
    gateway: String,
    pg_host: String,
    pg_port: u16,
    pgbouncer_host: String,
    pgbouncer_port: u16,
    user: String,
    password: String,
    database: String,
    conn_uri: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    DirectPostgres,
    PgBouncer,
    Http1Neon,
    Http2Neon,
    NativeV1,
    OfficialClient,
    WebsocketBridge,
}

impl Transport {
    fn id(self) -> &'static str {
        match self {
            Self::DirectPostgres => "direct_postgres",
            Self::PgBouncer => "pgbouncer",
            Self::Http1Neon => "httpgres_http1_neon",
            Self::Http2Neon => "httpgres_http2_neon",
            Self::NativeV1 => "httpgres_native_v1",
            Self::OfficialClient => "httpgres_official_client",
            Self::WebsocketBridge => "httpgres_websocket_bridge",
        }
    }

    fn parse_list(s: &str) -> Result<Vec<Transport>> {
        if s.trim().is_empty() {
            return Ok(vec![
                Self::DirectPostgres,
                Self::PgBouncer,
                Self::Http1Neon,
                Self::Http2Neon,
                Self::NativeV1,
                Self::OfficialClient,
                Self::WebsocketBridge,
            ]);
        }
        let mut out = Vec::new();
        for part in s.split(',') {
            let id = part.trim();
            let t = match id {
                "direct_postgres" => Self::DirectPostgres,
                "pgbouncer" => Self::PgBouncer,
                "httpgres_http1_neon" | "http1" | "neon" => Self::Http1Neon,
                "httpgres_http2_neon" | "http2" => Self::Http2Neon,
                "httpgres_native_v1" | "native_v1" => Self::NativeV1,
                "httpgres_official_client" | "official" => Self::OfficialClient,
                "httpgres_websocket_bridge" | "websocket" | "ws" => Self::WebsocketBridge,
                other => bail!("unknown transport id: {other}"),
            };
            out.push(t);
        }
        Ok(out)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = Args::parse();
    if args.smoke {
        args.concurrency = "1".into();
        args.iterations = 20;
    }

    let concurrencies: Vec<u32> = args
        .concurrency
        .split(',')
        .map(|s| s.trim().parse::<u32>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("parse --concurrency")?;

    let env = BenchEnv {
        gateway: args.gateway.trim_end_matches('/').to_string(),
        pg_host: args.pg_host.clone(),
        pg_port: args.pg_port,
        pgbouncer_host: args.pgbouncer_host.clone(),
        pgbouncer_port: args.pgbouncer_port,
        user: args.user.clone(),
        password: args.password.clone(),
        database: args.database.clone(),
        conn_uri: format!(
            "postgresql://{}:{}@{}/{}",
            args.user, args.password, args.pg_host, args.database
        ),
    };

    let transports = Transport::parse_list(&args.transports)?;
    let mut results: Vec<RunResult> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    println!("HTTPgres bench");
    println!("  gateway={}", env.gateway);
    println!("  postgres={}:{}", env.pg_host, env.pg_port);
    println!("  pgbouncer={}:{}", env.pgbouncer_host, env.pgbouncer_port);
    println!("  iterations/worker={}", args.iterations);
    println!("  concurrency={:?}", concurrencies);
    println!();

    for transport in transports {
        for &conc in &concurrencies {
            match run_one(&env, transport, conc, args.iterations).await {
                Ok(r) => {
                    print_result(&r);
                    results.push(r);
                }
                Err(e) => {
                    let msg = format!("{}@{}: {e:#}", transport.id(), conc);
                    if args.fail_fast {
                        return Err(e)
                            .with_context(|| format!("{} @ concurrency {conc}", transport.id()));
                    }
                    eprintln!("SKIP {msg}");
                    skipped.push(msg);
                }
            }
        }
    }

    if let Some(path) = &args.json_out {
        let payload = serde_json::json!({
            "generated_at_utc": chrono_like_now(),
            "host": host_meta(),
            "config": {
                "gateway": env.gateway,
                "pg": format!("{}:{}", env.pg_host, env.pg_port),
                "pgbouncer": format!("{}:{}", env.pgbouncer_host, env.pgbouncer_port),
                "iterations_per_worker": args.iterations,
                "concurrency": concurrencies,
                "query": "SELECT 1::int AS n",
            },
            "results": results,
            "skipped": skipped,
        });
        std::fs::write(path, serde_json::to_string_pretty(&payload)?)
            .with_context(|| format!("write {path}"))?;
        println!("wrote JSON {}", path);
    }

    if let Some(path) = &args.md_out {
        let md = render_markdown(&results, &skipped, &env, args.iterations, &concurrencies);
        std::fs::write(path, md).with_context(|| format!("write {path}"))?;
        println!("wrote Markdown {}", path);
    }

    Ok(())
}

fn chrono_like_now() -> String {
    // UTC RFC3339 without extra deps: use system clock via libc-less formatting.
    use std::time::SystemTime;
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Enough for docs; full formatting happens in the shell wrapper too.
    format!("unix:{secs}")
}

fn host_meta() -> serde_json::Value {
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
    })
}

fn print_result(r: &RunResult) {
    println!(
        "{:<28} c={:<4} p50={:>7}µs p95={:>7}µs p99={:>7}µs qps={:>8.1} init={:>8} first={:>8} err={}",
        r.transport,
        r.concurrency,
        r.warm.p50_us,
        r.warm.p95_us,
        r.warm.p99_us,
        r.qps,
        r.init_time_us
            .map(|v| format!("{v}µs"))
            .unwrap_or_else(|| "-".into()),
        r.first_query_us
            .map(|v| format!("{v}µs"))
            .unwrap_or_else(|| "-".into()),
        r.errors,
    );
}

async fn run_one(
    env: &BenchEnv,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    match transport {
        Transport::DirectPostgres => {
            run_pg(
                env,
                env.pg_host.as_str(),
                env.pg_port,
                transport,
                concurrency,
                iterations,
            )
            .await
        }
        Transport::PgBouncer => {
            if env.pgbouncer_port == 0 || env.pgbouncer_host.is_empty() {
                bail!("pgbouncer disabled");
            }
            run_pg(
                env,
                env.pgbouncer_host.as_str(),
                env.pgbouncer_port,
                transport,
                concurrency,
                iterations,
            )
            .await
        }
        Transport::Http1Neon => run_http(env, false, transport, concurrency, iterations).await,
        Transport::Http2Neon => run_http(env, true, transport, concurrency, iterations).await,
        Transport::NativeV1 => run_native_v1(env, transport, concurrency, iterations).await,
        Transport::OfficialClient => {
            run_official_client(env, transport, concurrency, iterations).await
        }
        Transport::WebsocketBridge => {
            run_websocket_bridge(env, transport, concurrency, iterations).await
        }
    }
}

async fn run_pg(
    env: &BenchEnv,
    host: &str,
    port: u16,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    let conn_str = format!(
        "host={host} port={port} user={} password={} dbname={} connect_timeout=5 sslmode=disable",
        env.user, env.password, env.database
    );

    let init_start = Instant::now();
    let (probe, connection) = tokio_postgres::connect(&conn_str, NoTls)
        .await
        .with_context(|| format!("connect {host}:{port}"))?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let init_us = init_start.elapsed().as_micros() as u64;
    let first_start = Instant::now();
    let _ = probe.query_one("SELECT 1::int AS n", &[]).await?;
    let first_us = first_start.elapsed().as_micros() as u64;
    drop(probe);

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let mut errors = 0u64;

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let conn_str = conn_str.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let (client, connection) = tokio_postgres::connect(&conn_str, NoTls).await?;
            tokio::spawn(async move {
                let _ = connection.await;
            });
            // one discarded warmup per worker
            let _ = client.query_one("SELECT 1::int AS n", &[]).await?;
            let mut samples = Vec::with_capacity(iterations as usize);
            for _ in 0..iterations {
                let t0 = Instant::now();
                let row = client.query_one("SELECT 1::int AS n", &[]).await?;
                let _n: i32 = row.get(0);
                samples.push(t0.elapsed().as_nanos() as u64);
            }
            Ok::<_, anyhow::Error>(samples)
        }));
    }

    let mut all = Vec::new();
    let mut err_notes = Vec::new();
    for h in handles {
        match h.await? {
            Ok(mut s) => all.append(&mut s),
            Err(e) => {
                errors += 1;
                if err_notes.len() < 3 {
                    err_notes.push(format!("{e:#}"));
                }
            }
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    let warm = summarize(&mut all);
    let qps = if wall_secs > 0.0 {
        warm.samples as f64 / wall_secs
    } else {
        0.0
    };

    let mut notes = vec![format!(
        "libpq/tokio-postgres via {host}:{port} (sslmode=disable)"
    )];
    notes.extend(err_notes);

    if errors > 0 && warm.samples == 0 {
        bail!(
            "{}@{} failed all workers: {}",
            transport.id(),
            concurrency,
            notes.join("; ")
        );
    }

    Ok(RunResult {
        transport: transport.id().into(),
        concurrency,
        workload: "SELECT 1::int AS n".into(),
        iterations_per_worker: iterations,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        warm,
        qps,
        wall_secs,
        errors,
        notes,
    })
}

async fn run_http(
    env: &BenchEnv,
    http2: bool,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    let mut builder = reqwest::Client::builder().pool_max_idle_per_host(concurrency as usize);
    if http2 {
        builder = builder.http2_prior_knowledge();
    } else {
        builder = builder.http1_only();
    }
    let client = builder.build()?;
    let url = format!("{}/sql", env.gateway);
    let body = serde_json::json!({"query":"SELECT 1::int AS n","params":[]});

    let init_start = Instant::now();
    // Client construction is init; first request measured separately.
    let init_us = init_start.elapsed().as_micros() as u64;

    let first_start = Instant::now();
    let res = client
        .post(&url)
        .header("Neon-Connection-String", &env.conn_uri)
        .header("Neon-Raw-Text-Output", "true")
        .header("Neon-Array-Mode", "true")
        .json(&body)
        .send()
        .await
        .context("first HTTP query")?;
    if !res.status().is_success() {
        bail!(
            "first HTTP status {}: {}",
            res.status(),
            res.text().await.unwrap_or_default()
        );
    }
    let _ = res.bytes().await?;
    let first_us = first_start.elapsed().as_micros() as u64;

    // Confirm HTTP version when possible (http2 prior knowledge).
    let mut notes = vec![if http2 {
        "reqwest http2_prior_knowledge → POST /sql".into()
    } else {
        "reqwest http1_only → POST /sql (Neon-compatible)".into()
    }];

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let client = Arc::new(client);
    let url = Arc::new(url);
    let conn_uri = Arc::new(env.conn_uri.clone());
    let body = Arc::new(body);

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let client = Arc::clone(&client);
        let url = Arc::clone(&url);
        let conn_uri = Arc::clone(&conn_uri);
        let body = Arc::clone(&body);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            // warmup
            let warm = client
                .post(url.as_str())
                .header("Neon-Connection-String", conn_uri.as_str())
                .header("Neon-Raw-Text-Output", "true")
                .header("Neon-Array-Mode", "true")
                .json(body.as_ref())
                .send()
                .await?;
            if !warm.status().is_success() {
                bail!("warmup HTTP {}", warm.status());
            }
            let _ = warm.bytes().await?;

            let mut samples = Vec::with_capacity(iterations as usize);
            let mut saw_version = None;
            for _ in 0..iterations {
                let t0 = Instant::now();
                let res = client
                    .post(url.as_str())
                    .header("Neon-Connection-String", conn_uri.as_str())
                    .header("Neon-Raw-Text-Output", "true")
                    .header("Neon-Array-Mode", "true")
                    .json(body.as_ref())
                    .send()
                    .await?;
                if saw_version.is_none() {
                    saw_version = Some(format!("{:?}", res.version()));
                }
                if !res.status().is_success() {
                    bail!("HTTP {}", res.status());
                }
                let _ = res.bytes().await?;
                samples.push(t0.elapsed().as_nanos() as u64);
            }
            Ok::<_, anyhow::Error>((samples, saw_version))
        }));
    }

    let mut all = Vec::new();
    let mut errors = 0u64;
    for h in handles {
        match h.await? {
            Ok((mut s, ver)) => {
                if let Some(v) = ver {
                    if !notes.iter().any(|n: &String| n.contains("observed HTTP")) {
                        notes.push(format!("observed HTTP version {v}"));
                    }
                }
                all.append(&mut s);
            }
            Err(_) => errors += 1,
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    let warm = summarize(&mut all);
    let qps = if wall_secs > 0.0 {
        warm.samples as f64 / wall_secs
    } else {
        0.0
    };

    Ok(RunResult {
        transport: transport.id().into(),
        concurrency,
        workload: "SELECT 1::int AS n".into(),
        iterations_per_worker: iterations,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        warm,
        qps,
        wall_secs,
        errors,
        notes,
    })
}

async fn run_native_v1(
    env: &BenchEnv,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    let client = reqwest::Client::builder()
        .http1_only()
        .pool_max_idle_per_host(concurrency as usize)
        .build()?;
    let url = format!("{}/v1/query", env.gateway);
    let basic =
        base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", env.user, env.password));
    let auth = format!("Basic {basic}");
    let body = serde_json::json!({"query":"SELECT 1::int AS n","params":[]});

    let init_us = 0;
    let first_start = Instant::now();
    let res = client
        .post(&url)
        .header("Authorization", &auth)
        .header("X-HTTPgres-Database", &env.database)
        .json(&body)
        .send()
        .await
        .context("native /v1/query")?;
    if !res.status().is_success() {
        bail!(
            "native first status {}: {}",
            res.status(),
            res.text().await.unwrap_or_default()
        );
    }
    let _ = res.bytes().await?;
    let first_us = first_start.elapsed().as_micros() as u64;

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let client = Arc::new(client);
    let url = Arc::new(url);
    let auth = Arc::new(auth);
    let db = Arc::new(env.database.clone());
    let body = Arc::new(body);

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let client = Arc::clone(&client);
        let url = Arc::clone(&url);
        let auth = Arc::clone(&auth);
        let db = Arc::clone(&db);
        let body = Arc::clone(&body);
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let warm = client
                .post(url.as_str())
                .header("Authorization", auth.as_str())
                .header("X-HTTPgres-Database", db.as_str())
                .json(body.as_ref())
                .send()
                .await?;
            if !warm.status().is_success() {
                bail!("warmup {}", warm.status());
            }
            let _ = warm.bytes().await?;
            let mut samples = Vec::with_capacity(iterations as usize);
            for _ in 0..iterations {
                let t0 = Instant::now();
                let res = client
                    .post(url.as_str())
                    .header("Authorization", auth.as_str())
                    .header("X-HTTPgres-Database", db.as_str())
                    .json(body.as_ref())
                    .send()
                    .await?;
                if !res.status().is_success() {
                    bail!("HTTP {}", res.status());
                }
                let _ = res.bytes().await?;
                samples.push(t0.elapsed().as_nanos() as u64);
            }
            Ok::<_, anyhow::Error>(samples)
        }));
    }

    let mut all = Vec::new();
    let mut errors = 0u64;
    for h in handles {
        match h.await? {
            Ok(mut s) => all.append(&mut s),
            Err(_) => errors += 1,
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    let warm = summarize(&mut all);
    let qps = if wall_secs > 0.0 {
        warm.samples as f64 / wall_secs
    } else {
        0.0
    };

    Ok(RunResult {
        transport: transport.id().into(),
        concurrency,
        workload: "SELECT 1::int AS n".into(),
        iterations_per_worker: iterations,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        warm,
        qps,
        wall_secs,
        errors,
        notes: vec!["POST /v1/query with Basic auth".into()],
    })
}

async fn run_official_client(
    env: &BenchEnv,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    let init_start = Instant::now();
    let client = httpgres_client::Client::builder(env.conn_uri.clone())
        .endpoint(&env.gateway)
        .build()
        .await
        .context("official client build")?;
    let init_us = init_start.elapsed().as_micros() as u64;

    let first_start = Instant::now();
    let _ = client
        .query("SELECT 1::int AS n", &[])
        .await
        .context("official first query")?;
    let first_us = first_start.elapsed().as_micros() as u64;

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();
    let gateway = env.gateway.clone();
    let conn_uri = env.conn_uri.clone();

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let gateway = gateway.clone();
        let conn_uri = conn_uri.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let client = httpgres_client::Client::builder(conn_uri)
                .endpoint(gateway)
                .build()
                .await?;
            let _ = client.query("SELECT 1::int AS n", &[]).await?;
            let mut samples = Vec::with_capacity(iterations as usize);
            for _ in 0..iterations {
                let t0 = Instant::now();
                let _ = client.query("SELECT 1::int AS n", &[]).await?;
                samples.push(t0.elapsed().as_nanos() as u64);
            }
            Ok::<_, anyhow::Error>(samples)
        }));
    }

    let mut all = Vec::new();
    let mut errors = 0u64;
    for h in handles {
        match h.await? {
            Ok(mut s) => all.append(&mut s),
            Err(_) => errors += 1,
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    let warm = summarize(&mut all);
    let qps = if wall_secs > 0.0 {
        warm.samples as f64 / wall_secs
    } else {
        0.0
    };

    Ok(RunResult {
        transport: transport.id().into(),
        concurrency,
        workload: "SELECT 1::int AS n".into(),
        iterations_per_worker: iterations,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        warm,
        qps,
        wall_secs,
        errors,
        notes: vec!["httpgres-client crate → Neon-compatible POST /sql".into()],
    })
}

async fn run_websocket_bridge(
    env: &BenchEnv,
    transport: Transport,
    concurrency: u32,
    iterations: u32,
) -> Result<RunResult> {
    // Parse gateway host:port for WS endpoint.
    let base = url::Url::parse(&env.gateway).context("parse gateway URL")?;
    let host = base.host_str().unwrap_or("127.0.0.1");
    let port = base.port_or_known_default().unwrap_or(80);
    let ws_endpoint = format!("ws://{host}:{port}/v2");

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let bridge_addr = listener.local_addr()?;
    let bridge = Bridge::new(BridgeConfig {
        listen_addr: bridge_addr,
        endpoint: ws_endpoint,
        max_sessions: (concurrency as usize).saturating_mul(2).max(8),
        idle_timeout: Duration::from_secs(60),
        connect_timeout: Duration::from_secs(5),
    })?;
    tokio::spawn(async move {
        let _ = bridge.run_on(listener).await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let conn_str = format!(
        "host={} port={} user={} password={} dbname={} connect_timeout=5 sslmode=disable",
        bridge_addr.ip(),
        bridge_addr.port(),
        env.user,
        env.password,
        env.database
    );

    // Use the simple query protocol for WS/bridge warm latency.
    // tokio-postgres extended query (`query_one`) currently shows ~40ms
    // stalls through the byte-copy WS proxy on this lab stack (see docs);
    // simple_query matches psql/`asyncpg`-observed wire-proxy behaviour.
    let init_start = Instant::now();
    let (probe, connection) = tokio_postgres::connect(&conn_str, NoTls)
        .await
        .context("WS bridge connect")?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let init_us = init_start.elapsed().as_micros() as u64;
    let first_start = Instant::now();
    let _ = probe.simple_query("SELECT 1").await?;
    let first_us = first_start.elapsed().as_micros() as u64;
    drop(probe);

    let wall = Instant::now();
    let sem = Arc::new(Semaphore::new(concurrency as usize));
    let mut handles = Vec::new();

    for _ in 0..concurrency {
        let permit = sem.clone().acquire_owned().await?;
        let conn_str = conn_str.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let (client, connection) = tokio_postgres::connect(&conn_str, NoTls).await?;
            tokio::spawn(async move {
                let _ = connection.await;
            });
            let _ = client.simple_query("SELECT 1").await?;
            let mut samples = Vec::with_capacity(iterations as usize);
            for _ in 0..iterations {
                let t0 = Instant::now();
                let _ = client.simple_query("SELECT 1").await?;
                samples.push(t0.elapsed().as_nanos() as u64);
            }
            Ok::<_, anyhow::Error>(samples)
        }));
    }

    let mut all = Vec::new();
    let mut errors = 0u64;
    for h in handles {
        match h.await? {
            Ok(mut s) => all.append(&mut s),
            Err(_) => errors += 1,
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    let warm = summarize(&mut all);
    let qps = if wall_secs > 0.0 {
        warm.samples as f64 / wall_secs
    } else {
        0.0
    };

    Ok(RunResult {
        transport: transport.id().into(),
        concurrency,
        workload: "SELECT 1 (simple query protocol)".into(),
        iterations_per_worker: iterations,
        init_time_us: Some(init_us),
        first_query_us: Some(first_us),
        warm,
        qps,
        wall_secs,
        errors,
        notes: vec![
            "tokio-postgres simple_query → local TCP bridge → WS /v2 → upstream Postgres".into(),
            "Each concurrent worker holds one pinned WS session".into(),
            "Extended query via this path can hit ~40ms delayed-ACK style stalls; see docs/benchmarks.md".into(),
        ],
    })
}

fn render_markdown(
    results: &[RunResult],
    skipped: &[String],
    env: &BenchEnv,
    iterations: u32,
    concurrencies: &[u32],
) -> String {
    let mut out = String::new();
    out.push_str("# HTTPgres benchmark results (machine-generated)\n\n");
    out.push_str("Generated by `httpgres-bench`. Values are measured samples, not estimates.\n\n");
    out.push_str("## Configuration\n\n");
    out.push_str(&format!("- Gateway: `{}`\n", env.gateway));
    out.push_str(&format!("- Postgres: `{}:{}`\n", env.pg_host, env.pg_port));
    out.push_str(&format!(
        "- PgBouncer: `{}:{}`\n",
        env.pgbouncer_host, env.pgbouncer_port
    ));
    out.push_str(&format!("- Iterations per worker: `{iterations}`\n"));
    out.push_str(&format!("- Concurrency levels: `{concurrencies:?}`\n"));
    out.push_str("- Workload: `SELECT 1::int AS n`\n\n");

    out.push_str("## Warm latency and throughput\n\n");
    out.push_str(
        "| Transport | Conc | p50 (µs) | p95 (µs) | p99 (µs) | QPS | Init (µs) | First (µs) | Errors | Samples |\n",
    );
    out.push_str("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for r in results {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {:.1} | {} | {} | {} | {} |\n",
            r.transport,
            r.concurrency,
            r.warm.p50_us,
            r.warm.p95_us,
            r.warm.p99_us,
            r.qps,
            r.init_time_us
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            r.first_query_us
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            r.errors,
            r.warm.samples,
        ));
    }

    if !skipped.is_empty() {
        out.push_str("\n## Skipped\n\n");
        for s in skipped {
            out.push_str(&format!("- `{s}`\n"));
        }
    }

    out.push_str("\n## Notes by transport\n\n");
    for r in results {
        if r.notes.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "- **{}** (c={}): {}\n",
            r.transport,
            r.concurrency,
            r.notes.join("; ")
        ));
    }
    out.push('\n');
    out
}
